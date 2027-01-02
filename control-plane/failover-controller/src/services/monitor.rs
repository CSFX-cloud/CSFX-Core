use anyhow::Result;
use entity::entities::agents;
use sea_orm::DatabaseConnection;
use shared::leader::LeaderLease;
use std::collections::HashSet;
use std::sync::Arc;
use tokio::sync::{Mutex, Semaphore};
use tokio::time::{interval, Duration, Instant};
use uuid::Uuid;

use crate::db::agents as agent_db;
use crate::services::alerting;
use crate::services::database_health::{DatabaseHealth, RECOVERY_GRACE};
use crate::services::failover::FailoverService;

const POLL_INTERVAL_SECS: u64 = 15;
const SOFT_THRESHOLD_SECS: i64 = 50;
const HARD_THRESHOLD_SECS: i64 = 300;
const MAX_PARALLEL_FAILOVERS: usize = 16;

fn recovery_grace() -> Duration {
    let Ok(raw) = std::env::var("CSFX_FAILOVER_GRACE_SECS") else {
        return RECOVERY_GRACE;
    };
    match raw.parse() {
        Ok(secs) => Duration::from_secs(secs),
        Err(_) => {
            crate::log_warn!(
                "monitor",
                &format!("Invalid CSFX_FAILOVER_GRACE_SECS value={}", raw)
            );
            RECOVERY_GRACE
        }
    }
}

type InFlight = Arc<Mutex<HashSet<Uuid>>>;
type Permits = Arc<Semaphore>;

pub async fn run(db: DatabaseConnection, leader: LeaderLease) {
    tokio::join!(
        failover_loop(db.clone(), leader.clone()),
        alerting::run(db, leader)
    );
}

async fn failover_loop(db: DatabaseConnection, leader: LeaderLease) {
    let failover = Arc::new(FailoverService::new(db.clone()));
    let in_flight = InFlight::default();
    let mut tick = interval(Duration::from_secs(POLL_INTERVAL_SECS));
    let permits = Permits::new(Semaphore::new(MAX_PARALLEL_FAILOVERS));
    let mut database_health = DatabaseHealth::new(recovery_grace());
    database_health.record_interruption();

    loop {
        tick.tick().await;

        if !leader.is_leader() {
            database_health.record_interruption();
            continue;
        }
        if let Err(e) = run_pass(
            &db,
            &leader,
            &failover,
            &in_flight,
            &permits,
            &mut database_health,
        )
        .await
        {
            database_health.record_interruption();
            crate::log_error!("monitor", &format!("Failover pass failed err={:#}", e));
        }
    }
}

async fn run_pass(
    db: &DatabaseConnection,
    leader: &LeaderLease,
    failover: &Arc<FailoverService>,
    in_flight: &InFlight,
    permits: &Permits,
    database_health: &mut DatabaseHealth,
) -> Result<()> {
    let (degraded, offline) =
        agent_db::get_stale_agents(db, SOFT_THRESHOLD_SECS, HARD_THRESHOLD_SECS).await?;
    database_health.record_success(Instant::now());
    if !leader.is_leader() {
        return Ok(());
    }

    mark_degraded(db, &degraded).await?;
    database_health.record_success(Instant::now());
    if offline.is_empty() || !leader.is_leader() {
        return Ok(());
    }
    if !database_health.settled(Instant::now()) {
        crate::log_warn!(
            "monitor",
            &format!(
                "Database recently unavailable, deferring failover stale={}",
                offline.len()
            )
        );
        return Ok(());
    }

    for agent_id in agents_to_fail_over(db, leader, offline).await? {
        start_failover(leader, failover, in_flight, permits, agent_id).await;
    }
    database_health.record_success(Instant::now());
    Ok(())
}

fn ids_of(agents: &[agents::Model]) -> Vec<Uuid> {
    agents.iter().map(|agent| agent.id).collect()
}

async fn mark_degraded(db: &DatabaseConnection, agents: &[agents::Model]) -> Result<()> {
    for agent in agent_db::transition_agents(db, &ids_of(agents), "Online", "Degraded").await? {
        crate::log_warn!(
            "monitor",
            &format!(
                "Agent degraded agent_id={} last_heartbeat={:?}",
                agent.id, agent.last_heartbeat
            )
        );
    }
    Ok(())
}

fn silent_minority(silent: u64, fleet: u64) -> bool {
    silent.saturating_mul(2) <= fleet
}

async fn agents_to_fail_over(
    db: &DatabaseConnection,
    leader: &LeaderLease,
    offline: Vec<agents::Model>,
) -> Result<HashSet<Uuid>> {
    let (silent, fleet) = agent_db::count_silent_and_fleet(db, SOFT_THRESHOLD_SECS).await?;
    if !silent_minority(silent, fleet) {
        crate::log_warn!(
            "monitor",
            &format!(
                "Majority of fleet silent, skipping failover control_plane_isolation_suspected=true silent={} fleet={}",
                silent, fleet
            )
        );
        return Ok(HashSet::new());
    }
    if !leader.is_leader() {
        return Ok(HashSet::new());
    }

    let (known, newly_lost): (Vec<_>, Vec<_>) = offline
        .into_iter()
        .partition(|agent| agent.status == "Offline");
    let marked =
        agent_db::transition_agents(db, &ids_of(&newly_lost), "Degraded", "Offline").await?;
    for agent in &marked {
        crate::log_warn!("monitor", &format!("Agent offline agent_id={}", agent.id));
    }
    let lost = [ids_of(&known), ids_of(&marked)].concat();
    agent_db::with_active_assignments(db, &lost).await
}

async fn start_failover(
    leader: &LeaderLease,
    failover: &Arc<FailoverService>,
    in_flight: &InFlight,
    permits: &Permits,
    agent_id: Uuid,
) {
    if !in_flight.lock().await.insert(agent_id) {
        return;
    }

    crate::log_warn!(
        "monitor",
        &format!("Triggering failover agent_id={}", agent_id)
    );

    let failover = failover.clone();
    let in_flight = in_flight.clone();
    let permits = permits.clone();
    let leader = leader.clone();
    tokio::spawn(async move {
        let _permit = permits.acquire_owned().await;
        if let Err(e) = failover
            .handle_failover(agent_id, || leader.is_leader())
            .await
        {
            crate::log_error!(
                "monitor",
                &format!("Failover failed agent_id={} err={}", agent_id, e)
            );
        }
        in_flight.lock().await.remove(&agent_id);
    });
}

#[cfg(test)]
mod tests {
    use super::silent_minority;

    #[test]
    fn single_host_loss_triggers_failover() {
        assert!(silent_minority(1, 3));
        assert!(silent_minority(1, 2));
        assert!(silent_minority(2, 4));
    }

    #[test]
    fn fleet_wide_silence_blocks_failover() {
        assert!(!silent_minority(2, 3));
        assert!(!silent_minority(2, 2));
        assert!(!silent_minority(1, 1));
        assert!(!silent_minority(1, 0));
    }
}
