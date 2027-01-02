use entity::entities::{agents, ingress_routes, workloads};
use sea_orm::{ColumnTrait, Condition, DatabaseConnection, DbErr, EntityTrait, QueryFilter};
use serde_json::Value;
use std::collections::HashMap;
use uuid::Uuid;

use crate::ingress_sync::RouteTarget;

pub fn node_port_for(ports: &Value, container_port: u16) -> Option<u16> {
    ports.as_array()?.iter().find_map(|mapping| {
        let matches = mapping["container_port"].as_u64() == Some(u64::from(container_port));
        let node_port = mapping["node_port"].as_u64()?;
        if matches {
            u16::try_from(node_port).ok()
        } else {
            None
        }
    })
}

fn is_replica_of(candidate: &workloads::Model, target: &workloads::Model) -> bool {
    candidate.id == target.id
        || (target.spread_key.is_some()
            && candidate.spread_key == target.spread_key
            && candidate.resource_group_id == target.resource_group_id)
}

fn backend_url(
    workload: &workloads::Model,
    container_port: u16,
    agents: &HashMap<Uuid, agents::Model>,
) -> Option<String> {
    if workload.status != "running" {
        return None;
    }
    let agent = agents.get(&workload.assigned_agent_id?)?;
    let tunnel_ip = agent.wg_tunnel_ip.as_deref()?;
    let node_port = node_port_for(workload.ports.as_ref()?, container_port)?;
    Some(format!("http://{tunnel_ip}:{node_port}"))
}

pub fn resolve_target(
    route: ingress_routes::Model,
    candidates: &[workloads::Model],
    agents: &HashMap<Uuid, agents::Model>,
) -> Option<RouteTarget> {
    let workload_id = route.workload_id?;
    let target = candidates.iter().find(|row| row.id == workload_id)?;
    let container_port = u16::try_from(route.container_port).ok()?;
    let mut backends: Vec<String> = candidates
        .iter()
        .filter(|candidate| is_replica_of(candidate, target))
        .filter_map(|replica| backend_url(replica, container_port, agents))
        .collect();
    if backends.is_empty() {
        return None;
    }
    backends.sort();
    Some(RouteTarget {
        id: route.id,
        hostname: route.hostname,
        tls: route.tls,
        auth_required: route.auth_required,
        backends,
    })
}

async fn with_replicas(
    db: &DatabaseConnection,
    workload_ids: Vec<Uuid>,
) -> Result<Vec<workloads::Model>, DbErr> {
    let targets = workloads::Entity::find()
        .filter(workloads::Column::Id.is_in(workload_ids))
        .all(db)
        .await?;
    let spread_keys: Vec<&String> = targets
        .iter()
        .filter_map(|row| row.spread_key.as_ref())
        .collect();
    let groups: Vec<Uuid> = targets
        .iter()
        .filter_map(|row| row.resource_group_id)
        .collect();
    let siblings = Condition::all()
        .add(workloads::Column::ResourceGroupId.is_in(groups))
        .add(workloads::Column::SpreadKey.is_in(spread_keys))
        .add(workloads::Column::Id.is_not_in(targets.iter().map(|row| row.id)));
    let mut rows = workloads::Entity::find().filter(siblings).all(db).await?;
    rows.extend(targets);
    Ok(rows)
}

pub async fn reachable_agents(
    db: &DatabaseConnection,
    agent_ids: Vec<Uuid>,
) -> Result<HashMap<Uuid, agents::Model>, DbErr> {
    Ok(agents::Entity::find()
        .filter(agents::Column::Id.is_in(agent_ids))
        .filter(agents::Column::Status.is_in(["Online", "Degraded"]))
        .all(db)
        .await?
        .into_iter()
        .map(|agent| (agent.id, agent))
        .collect())
}

pub async fn workload_targets(
    db: &DatabaseConnection,
    gateway_id: Uuid,
) -> Result<Vec<RouteTarget>, DbErr> {
    let routes = ingress_routes::Entity::find()
        .filter(ingress_routes::Column::GatewayId.eq(gateway_id))
        .all(db)
        .await?;
    if routes.is_empty() {
        return Ok(Vec::new());
    }

    let workload_ids = routes
        .iter()
        .filter_map(|route| route.workload_id)
        .collect();
    let candidates = with_replicas(db, workload_ids).await?;
    let agent_ids: Vec<Uuid> = candidates
        .iter()
        .filter_map(|workload| workload.assigned_agent_id)
        .collect();
    let agents = reachable_agents(db, agent_ids).await?;

    Ok(routes
        .into_iter()
        .filter_map(|route| resolve_target(route, &candidates, &agents))
        .collect())
}

#[cfg(test)]
mod tests;
