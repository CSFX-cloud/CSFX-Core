use std::collections::HashMap;

use entity::entities::agents;
use sea_orm::DatabaseConnection;
use shared::leader::LeaderLease;
use tokio::time::{interval, Duration};
use uuid::Uuid;

use crate::db::agent_metrics::{self, SustainedFloor};
use crate::db::agents as agent_db;
use crate::db::events::{self, OpenEvents};
use crate::services::eviction::{EvictionService, Pressure};
use crate::services::{hardware_alerts, status_alerts};

const ALERT_INTERVAL_SECS: u64 = 15;

const PRESSURE_RULES: [(&str, Pressure); 2] = [
    ("high_memory", Pressure::Memory),
    ("high_cpu", Pressure::Cpu),
];

async fn load_open_events(db: &DatabaseConnection) -> anyhow::Result<OpenEvents> {
    let event_types = [
        &hardware_alerts::EVENT_TYPES[..],
        &status_alerts::EVENT_TYPES[..],
    ]
    .concat();
    events::open_by_agent(db, &event_types).await
}

pub async fn run(db: DatabaseConnection, leader: LeaderLease) {
    let eviction = EvictionService::new(db.clone());
    let mut tick = interval(Duration::from_secs(ALERT_INTERVAL_SECS));

    loop {
        tick.tick().await;
        if !leader.is_leader() {
            continue;
        }
        if let Err(e) = round(&db, &eviction, &leader).await {
            crate::log_error!("alerting", &format!("Alert round failed err={}", e));
        }
    }
}

pub async fn round(
    db: &DatabaseConnection,
    eviction: &EvictionService,
    leader: &LeaderLease,
) -> anyhow::Result<()> {
    let agents = agent_db::get_agents_for_alerting(db).await?;
    let floors =
        agent_metrics::sustained_floors(db, hardware_alerts::SUSTAINED_WINDOW_SECS).await?;
    let open = load_open_events(db).await?;

    check_hardware(db, &agents, &open, &floors).await;
    if !leader.is_leader() {
        return Ok(());
    }
    let open = load_open_events(db).await?;
    relieve_pressure(eviction, leader, &agents, &open).await;
    if !leader.is_leader() {
        return Ok(());
    }
    for agent in &agents {
        status_alerts::check_agent(db, agent, &open).await;
    }
    Ok(())
}

async fn check_hardware(
    db: &DatabaseConnection,
    agents: &[agents::Model],
    open: &OpenEvents,
    floors: &HashMap<Uuid, SustainedFloor>,
) {
    for agent in agents {
        hardware_alerts::check_agent(db, agent, open, floors.get(&agent.id)).await;
    }
}

async fn relieve_pressure(
    eviction: &EvictionService,
    leader: &LeaderLease,
    agents: &[agents::Model],
    open: &OpenEvents,
) {
    for agent in agents.iter().filter(|agent| agent.status == "Online") {
        if !leader.is_leader() {
            return;
        }
        let Some((_, pressure)) = PRESSURE_RULES
            .iter()
            .find(|(event_type, _)| open.contains_key(&(agent.id, event_type.to_string())))
        else {
            continue;
        };
        if let Err(e) = eviction.relieve(agent.id, *pressure).await {
            crate::log_error!(
                "alerting",
                &format!("Eviction failed agent_id={} err={}", agent.id, e)
            );
        }
    }
}
