use anyhow::Result;
use chrono::Utc;
use entity::entities::{agents, volumes, workloads};
use sea_orm::sea_query::Expr;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, QuerySelect, Set,
};
use std::collections::HashSet;
use uuid::Uuid;

pub async fn transition_agents(
    db: &DatabaseConnection,
    agent_ids: &[Uuid],
    from: &str,
    to: &str,
) -> Result<Vec<agents::Model>> {
    if agent_ids.is_empty() {
        return Ok(Vec::new());
    }
    Ok(agents::Entity::update_many()
        .col_expr(agents::Column::Status, Expr::value(to))
        .col_expr(
            agents::Column::UpdatedAt,
            Expr::value(Utc::now().naive_utc()),
        )
        .filter(agents::Column::Id.is_in(agent_ids.iter().copied()))
        .filter(agents::Column::Status.eq(from))
        .exec_with_returning(db)
        .await?)
}

pub async fn set_maintenance(
    db: &DatabaseConnection,
    agent_id: Uuid,
    until: Option<chrono::NaiveDateTime>,
) -> Result<()> {
    let agent = agents::Entity::find_by_id(agent_id)
        .one(db)
        .await?
        .ok_or_else(|| anyhow::anyhow!("Agent not found agent_id={}", agent_id))?;

    let mut active: agents::ActiveModel = agent.into();
    active.maintenance_until = Set(until);
    active.update(db).await?;

    Ok(())
}

pub async fn get_agents_for_alerting(db: &DatabaseConnection) -> Result<Vec<agents::Model>> {
    let now = Utc::now().naive_utc();

    let agents = agents::Entity::find()
        .filter(
            agents::Column::MaintenanceUntil
                .is_null()
                .or(agents::Column::MaintenanceUntil.lt(now)),
        )
        .all(db)
        .await?;

    Ok(agents)
}

fn publish_heartbeat_lag(agents: &[agents::Model], now: chrono::NaiveDateTime) {
    let lag = agents
        .iter()
        .filter(|agent| agent.status != "Offline")
        .filter(|agent| agent.maintenance_until.is_none_or(|until| until <= now))
        .filter_map(|agent| agent.last_heartbeat)
        .map(|seen| (now - seen).num_milliseconds())
        .max()
        .unwrap_or(0);
    shared::observability::set_agent_heartbeat_lag_seconds(lag.max(0) as f64 / 1000.0);
}

pub async fn get_stale_agents(
    db: &DatabaseConnection,
    soft_threshold_secs: i64,
    hard_threshold_secs: i64,
) -> Result<(Vec<agents::Model>, Vec<agents::Model>)> {
    let now = Utc::now().naive_utc();
    let soft_cutoff = now - chrono::Duration::seconds(soft_threshold_secs);
    let hard_cutoff = now - chrono::Duration::seconds(hard_threshold_secs);

    let all = agents::Entity::find()
        .filter(agents::Column::Status.is_in(["Online", "Degraded", "Offline"]))
        .all(db)
        .await?;

    publish_heartbeat_lag(&all, now);

    let mut degraded = Vec::new();
    let mut offline = Vec::new();

    for agent in all {
        if agent.maintenance_until.is_some_and(|until| until > now) {
            continue;
        }

        let last_hb = match agent.last_heartbeat {
            Some(ts) => ts,
            None => continue,
        };

        if last_hb < hard_cutoff && agent.status != "Online" {
            offline.push(agent);
        } else if last_hb < soft_cutoff && agent.status == "Online" {
            degraded.push(agent);
        }
    }

    Ok((degraded, offline))
}

pub async fn count_silent_and_fleet(
    db: &DatabaseConnection,
    soft_threshold_secs: i64,
) -> Result<(u64, u64)> {
    let now = Utc::now().naive_utc();
    let cutoff = now - chrono::Duration::seconds(soft_threshold_secs);

    let fleet: Vec<agents::Model> = agents::Entity::find()
        .filter(agents::Column::Status.is_in(["Online", "Degraded", "Offline"]))
        .all(db)
        .await?
        .into_iter()
        .filter(|agent| agent.maintenance_until.is_none_or(|until| until <= now))
        .collect();

    let silent = fleet
        .iter()
        .filter(|agent| agent.last_heartbeat.is_some_and(|seen| seen < cutoff))
        .count();

    Ok((silent as u64, fleet.len() as u64))
}

pub async fn with_active_assignments(
    db: &DatabaseConnection,
    agent_ids: &[Uuid],
) -> Result<HashSet<Uuid>> {
    let mut assigned: HashSet<Uuid> = workloads::Entity::find()
        .select_only()
        .column(workloads::Column::AssignedAgentId)
        .distinct()
        .filter(workloads::Column::AssignedAgentId.is_in(agent_ids.iter().copied()))
        .filter(workloads::Column::Status.is_in(shared::workload_status::ACTIVE_STATUSES))
        .into_tuple::<Uuid>()
        .all(db)
        .await?
        .into_iter()
        .collect();
    assigned.extend(
        volumes::Entity::find()
            .select_only()
            .column(volumes::Column::AttachedToAgent)
            .distinct()
            .filter(volumes::Column::AttachedToAgent.is_in(agent_ids.iter().copied()))
            .into_tuple::<Uuid>()
            .all(db)
            .await?,
    );
    Ok(assigned)
}
