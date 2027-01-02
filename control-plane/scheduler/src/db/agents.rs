use entity::entities::{agent_metrics, agents, volumes, workloads};
use sea_orm::{
    sea_query::{Alias, Expr, SimpleExpr},
    ColumnTrait, DatabaseBackend, DatabaseConnection, EntityTrait, PaginatorTrait, QueryFilter,
    QuerySelect, Select, Statement,
};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

use crate::models::workload::{node_ports_of, AgentResources};
use shared::bootstrap_tokens::{ROLE_MASTER, ROLE_WORKER};
use shared::master_scheduling::masters_schedulable;
use shared::workload_status::ACTIVE_STATUSES;

const MILLICORES_PER_CORE: i32 = 1000;
const SYSTEM_RESERVE_FRACTION: f64 = 0.1;

pub async fn get_schedulable_agents(
    db: &DatabaseConnection,
) -> Result<Vec<AgentResources>, sea_orm::DbErr> {
    let masters_open = masters_schedulable(db).await?;
    let mut agents = get_online_agents_with_capacity(db, masters_open).await?;
    let mut reserved = get_reserved_by_agent(db).await?;

    for agent in agents.iter_mut() {
        let Some(reservation) = reserved.remove(&agent.agent_id) else {
            continue;
        };
        agent.free_cpu_millicores -= reservation.cpu_millicores;
        agent.free_memory_bytes -= reservation.memory_bytes;
        agent.free_disk_bytes -= reservation.disk_bytes;
        agent.spread_counts = reservation.spread_counts;
        agent.used_node_ports = reservation.node_ports;
    }

    Ok(agents)
}

#[derive(Default)]
struct Reservation {
    cpu_millicores: i32,
    memory_bytes: i64,
    disk_bytes: i64,
    spread_counts: HashMap<String, u32>,
    node_ports: HashMap<u16, Uuid>,
}

async fn get_reserved_by_agent(
    db: &DatabaseConnection,
) -> Result<HashMap<Uuid, Reservation>, sea_orm::DbErr> {
    let mut reserved = get_reserved_resources(db).await?;
    for (agent_id, workload_id, ports) in get_held_ports(db).await? {
        reserved.entry(agent_id).or_default().node_ports.extend(
            node_ports_of(&ports)
                .into_iter()
                .map(|port| (port, workload_id)),
        );
    }
    Ok(reserved)
}

fn active_placements() -> Select<workloads::Entity> {
    workloads::Entity::find()
        .filter(workloads::Column::AssignedAgentId.is_not_null())
        .filter(workloads::Column::Status.is_in(ACTIVE_STATUSES))
}

fn total(column: workloads::Column, sql_type: &str) -> SimpleExpr {
    Expr::col(column).sum().cast_as(Alias::new(sql_type))
}

async fn get_reserved_resources(
    db: &DatabaseConnection,
) -> Result<HashMap<Uuid, Reservation>, sea_orm::DbErr> {
    let groups: Vec<(Uuid, Option<String>, i32, i64, i64, i64)> = active_placements()
        .select_only()
        .column(workloads::Column::AssignedAgentId)
        .column(workloads::Column::SpreadKey)
        .column_as(total(workloads::Column::CpuMillicores, "integer"), "cpu")
        .column_as(total(workloads::Column::MemoryBytes, "bigint"), "memory")
        .column_as(total(workloads::Column::DiskBytes, "bigint"), "disk")
        .column_as(workloads::Column::Id.count(), "replicas")
        .group_by(workloads::Column::AssignedAgentId)
        .group_by(workloads::Column::SpreadKey)
        .into_tuple()
        .all(db)
        .await?;

    let mut reserved: HashMap<Uuid, Reservation> = HashMap::new();
    for (agent_id, spread_key, cpu, memory, disk, replicas) in groups {
        let entry = reserved.entry(agent_id).or_default();
        entry.cpu_millicores += cpu;
        entry.memory_bytes += memory;
        entry.disk_bytes += disk;
        if let Some(key) = spread_key {
            entry.spread_counts.insert(key, replicas as u32);
        }
    }
    Ok(reserved)
}

async fn get_held_ports(
    db: &DatabaseConnection,
) -> Result<Vec<(Uuid, Uuid, serde_json::Value)>, sea_orm::DbErr> {
    active_placements()
        .filter(workloads::Column::DesiredState.ne("stopped"))
        .filter(workloads::Column::Ports.is_not_null())
        .select_only()
        .column(workloads::Column::AssignedAgentId)
        .column(workloads::Column::Id)
        .column(workloads::Column::Ports)
        .into_tuple()
        .all(db)
        .await
}

fn allocatable(total: f64, ratio: f64) -> f64 {
    total * (1.0 - SYSTEM_RESERVE_FRACTION) * ratio
}

const LATEST_METRICS_SQL: &str = "
SELECT latest.*
FROM agents
CROSS JOIN LATERAL (
    SELECT *
    FROM agent_metrics
    WHERE agent_metrics.agent_id = agents.id
    ORDER BY agent_metrics.timestamp DESC
    LIMIT 1
) latest
WHERE agents.status = 'Online' AND agents.cordoned = false";

async fn latest_metrics_by_agent(
    db: &DatabaseConnection,
) -> Result<HashMap<Uuid, agent_metrics::Model>, sea_orm::DbErr> {
    let rows = agent_metrics::Entity::find()
        .from_raw_sql(Statement::from_string(
            DatabaseBackend::Postgres,
            LATEST_METRICS_SQL,
        ))
        .all(db)
        .await?;
    Ok(rows.into_iter().map(|row| (row.agent_id, row)).collect())
}

async fn get_online_agents_with_capacity(
    db: &DatabaseConnection,
    masters_open: bool,
) -> Result<Vec<AgentResources>, sea_orm::DbErr> {
    let online_agents = agents::Entity::find()
        .filter(agents::Column::Status.eq("Online"))
        .filter(agents::Column::Cordoned.eq(false))
        .all(db)
        .await?;

    let mut latest_metrics = latest_metrics_by_agent(db).await?;
    let mut result = Vec::with_capacity(online_agents.len());

    for agent in online_agents {
        let Some(m) = latest_metrics.remove(&agent.id) else {
            continue;
        };

        let cpu_millicores = allocatable(
            (m.cpu_cores.unwrap_or(0) * MILLICORES_PER_CORE) as f64,
            agent.cpu_overcommit_ratio,
        ) as i32;
        let memory_bytes = allocatable(
            m.memory_total_bytes.unwrap_or(0) as f64,
            agent.memory_overcommit_ratio,
        ) as i64;
        let disk_bytes = allocatable(
            m.disk_total_bytes.unwrap_or(0) as f64,
            agent.disk_overcommit_ratio,
        ) as i64;

        result.push(AgentResources {
            agent_id: agent.id,
            allocatable_cpu_millicores: cpu_millicores,
            allocatable_memory_bytes: memory_bytes,
            free_cpu_millicores: cpu_millicores,
            free_memory_bytes: memory_bytes,
            free_disk_bytes: disk_bytes,
            kvm_capable: agent.kvm_capable,
            architecture: agent.architecture,
            tainted: agent.role == ROLE_MASTER && !masters_open,
            role: agent.role,
            zone: agent.zone,
            spread_counts: HashMap::new(),
            used_node_ports: HashMap::new(),
        });
    }

    Ok(result)
}

pub async fn count_workers(
    db: &DatabaseConnection,
    online_only: bool,
) -> Result<u64, sea_orm::DbErr> {
    let mut query = agents::Entity::find().filter(agents::Column::Role.eq(ROLE_WORKER));
    if online_only {
        query = query
            .filter(agents::Column::Status.eq("Online"))
            .filter(agents::Column::Cordoned.eq(false));
    }
    query.count(db).await
}

pub async fn get_role(
    db: &DatabaseConnection,
    agent_id: Uuid,
) -> Result<Option<String>, sea_orm::DbErr> {
    let agent = agents::Entity::find_by_id(agent_id).one(db).await?;
    Ok(agent.map(|agent| agent.role))
}

pub async fn get_agents_hosting_resource_groups(
    db: &DatabaseConnection,
    resource_group_ids: &[Uuid],
) -> Result<HashMap<Uuid, HashSet<Uuid>>, sea_orm::DbErr> {
    let mut hosting: HashMap<Uuid, HashSet<Uuid>> = HashMap::new();
    if resource_group_ids.is_empty() {
        return Ok(hosting);
    }
    let pairs: Vec<(Uuid, Uuid)> = active_placements()
        .filter(workloads::Column::ResourceGroupId.is_in(resource_group_ids.iter().copied()))
        .select_only()
        .column(workloads::Column::ResourceGroupId)
        .column(workloads::Column::AssignedAgentId)
        .distinct()
        .into_tuple()
        .all(db)
        .await?;
    for (resource_group_id, agent_id) in pairs {
        hosting
            .entry(resource_group_id)
            .or_default()
            .insert(agent_id);
    }
    Ok(hosting)
}

pub async fn get_volumes(
    db: &DatabaseConnection,
    volume_ids: &[Uuid],
) -> Result<HashMap<Uuid, volumes::Model>, sea_orm::DbErr> {
    if volume_ids.is_empty() {
        return Ok(HashMap::new());
    }
    Ok(volumes::Entity::find()
        .filter(volumes::Column::Id.is_in(volume_ids.iter().copied()))
        .all(db)
        .await?
        .into_iter()
        .map(|volume| (volume.id, volume))
        .collect())
}

pub fn pinned_agent(
    volume_ids: &[Uuid],
    volumes: &HashMap<Uuid, volumes::Model>,
    workload_id: Option<Uuid>,
) -> Result<Option<Uuid>, String> {
    let mut pins = volume_ids
        .iter()
        .filter_map(|id| volumes.get(id))
        .filter_map(|volume| volume_pin(volume, workload_id));
    let Some(pinned) = pins.next() else {
        return Ok(None);
    };
    match pins.find(|other| *other != pinned) {
        Some(other) => Err(format!(
            "Volume mounts require conflicting agents: {} vs {}",
            pinned, other
        )),
        None => Ok(Some(pinned)),
    }
}

fn volume_pin(volume: &volumes::Model, workload_id: Option<Uuid>) -> Option<Uuid> {
    let held_by_workload = workload_id.is_some() && volume.attached_to_workload == workload_id;
    if held_by_workload {
        return volume.home_agent_id;
    }
    volume.attached_to_agent.or(volume.home_agent_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn volume(
        attached_to_agent: Option<Uuid>,
        attached_to_workload: Option<Uuid>,
        home_agent_id: Option<Uuid>,
    ) -> volumes::Model {
        volumes::Model {
            id: Uuid::new_v4(),
            name: "v".to_string(),
            size_gb: 1,
            pool: "p".to_string(),
            image_name: "i".to_string(),
            status: "in_use".to_string(),
            attached_to_agent,
            attached_to_workload,
            mapped_device: None,
            organization_id: None,
            resource_group_id: None,
            managed_service_id: None,
            created_at: Default::default(),
            updated_at: None,
            site_id: String::new(),
            zone: String::new(),
            generation: 0,
            observed_generation: 0,
            node_local: home_agent_id.is_some(),
            home_agent_id,
        }
    }

    #[test]
    fn attachments_of_other_holders_pin_to_their_agent() {
        let agent = Uuid::new_v4();
        assert_eq!(
            volume_pin(&volume(Some(agent), None, None), None),
            Some(agent)
        );
        assert_eq!(
            volume_pin(
                &volume(Some(agent), Some(Uuid::new_v4()), None),
                Some(Uuid::new_v4())
            ),
            Some(agent)
        );
    }

    #[test]
    fn a_workload_may_move_its_own_shared_volumes_but_not_local_ones() {
        let dead_agent = Uuid::new_v4();
        let workload = Uuid::new_v4();
        assert_eq!(
            volume_pin(
                &volume(Some(dead_agent), Some(workload), None),
                Some(workload)
            ),
            None
        );
        assert_eq!(
            volume_pin(
                &volume(Some(dead_agent), Some(workload), Some(dead_agent)),
                Some(workload)
            ),
            Some(dead_agent)
        );
    }

    #[test]
    fn released_local_volumes_stay_on_their_home_node() {
        let home = Uuid::new_v4();
        assert_eq!(
            volume_pin(&volume(None, None, Some(home)), None),
            Some(home)
        );
    }

    #[test]
    fn mounts_pinned_to_different_nodes_are_rejected() {
        let first = volume(Some(Uuid::new_v4()), None, None);
        let second = volume(Some(Uuid::new_v4()), None, None);
        let ids = [first.id, second.id];
        let volumes = HashMap::from([(first.id, first), (second.id, second)]);
        assert!(pinned_agent(&ids, &volumes, None).is_err());
        assert!(pinned_agent(&ids[..1], &volumes, None).unwrap().is_some());
    }
}
