#[allow(dead_code)]
#[path = "../integration/common.rs"]
mod common;

use std::collections::HashMap;
use std::time::{Duration, Instant};

use entity::entities::workloads;
use sea_orm::{
    ColumnTrait, ConnectionTrait, DatabaseConnection, EntityTrait, QueryFilter, QuerySelect,
};
use uuid::Uuid;

use common::placing_exclusive;

const PLACEMENT_BUDGET: Duration = Duration::from_secs(120);

fn from_env(variable: &str, default: u32) -> u32 {
    std::env::var(variable)
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(default)
}

async fn execute(db: &DatabaseConnection, sql: String) {
    db.execute_unprepared(&sql)
        .await
        .expect("fixture must apply");
}

async fn clear(db: &DatabaseConnection) {
    execute(
        db,
        "DELETE FROM workloads WHERE name LIKE 'az-%'".to_string(),
    )
    .await;
    execute(db, "DELETE FROM agents WHERE name LIKE 'az-%'".to_string()).await;
}

async fn lose_a_zone(db: &DatabaseConnection, lost: u32, per_host: u32) {
    clear(db).await;
    execute(db, "UPDATE agents SET cordoned = true".to_string()).await;
    execute(db, format!(
        "INSERT INTO agents (id, name, hostname, agent_version, os_type, os_version, architecture, \
         status, last_heartbeat, registered_at, kvm_capable, role, zone) \
         SELECT gen_random_uuid(), 'az-' || n, 'az-' || n, 't', 'linux', 't', 'x86_64', \
         CASE WHEN n <= {lost} THEN 'Offline' ELSE 'Online' END, now(), now(), true, 'worker', 'zone-' || (n - 1) / {lost} \
         FROM generate_series(1, {lost} * 3) n"
    )).await;
    execute(db, "INSERT INTO agent_metrics (id, agent_id, timestamp, cpu_cores, memory_total_bytes, disk_total_bytes) \
         SELECT gen_random_uuid(), id, now(), 64, 274877906944, 17592186044416 FROM agents WHERE name LIKE 'az-%'".to_string()).await;
    execute(db, format!(
        "INSERT INTO workloads (id, name, image, cpu_millicores, memory_bytes, disk_bytes, status, \
         assigned_agent_id, created_at, spread_key, topology_spread) \
         SELECT gen_random_uuid(), 'az-' || a.name || '-' || n, 'i', 500, 1073741824, 1073741824, 'running', \
         a.id, now(), 'app-' || n || '-' || right(a.name, 2), 'soft' \
         FROM agents a, generate_series(1, {per_host}) n WHERE a.name LIKE 'az-%' AND a.status = 'Offline'"
    )).await;
    execute(
        db,
        "ANALYZE workloads; ANALYZE agents; ANALYZE agent_metrics".to_string(),
    )
    .await;
}

async fn lost_assignments(db: &DatabaseConnection) -> HashMap<Uuid, Vec<Uuid>> {
    let pairs: Vec<(Uuid, Uuid)> = workloads::Entity::find()
        .select_only()
        .column(workloads::Column::AssignedAgentId)
        .column(workloads::Column::Id)
        .filter(workloads::Column::Name.starts_with("az-"))
        .filter(workloads::Column::AssignedAgentId.is_not_null())
        .into_tuple()
        .all(db)
        .await
        .unwrap();
    let mut assignments: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
    for (agent_id, workload_id) in pairs {
        assignments.entry(agent_id).or_default().push(workload_id);
    }
    assignments
}

#[tokio::test]
#[ignore = "requires postgres"]
async fn workloads_of_a_lost_zone_are_placed_within_the_budget() {
    let fixture = placing_exclusive().await;
    let lost = from_env("CSFX_SCALE_LOST_HOSTS", 100);
    let per_host = from_env("CSFX_SCALE_WORKLOADS_PER_HOST", 18);
    lose_a_zone(&fixture.db, lost, per_host).await;
    let assignments = lost_assignments(&fixture.db).await;
    assert_eq!(assignments.len(), lost as usize);

    let started = Instant::now();
    for (agent_id, workload_ids) in &assignments {
        fixture
            .service
            .release_to_pending(workload_ids, *agent_id)
            .await
            .unwrap();
    }
    println!("hosts={lost} released={:?}", started.elapsed());
    let mut placed = 0;
    loop {
        let batch = fixture.service.retry_pending().await.unwrap();
        if batch == 0 {
            break;
        }
        placed += batch;
        println!("placed={placed} elapsed={:?}", started.elapsed());
    }
    let elapsed = started.elapsed();
    let moved = lost_assignments(&fixture.db).await;
    clear(&fixture.db).await;

    let placed_workloads: usize = moved.values().map(Vec::len).sum();
    assert_eq!(placed_workloads, (lost * per_host) as usize);
    assert!(moved
        .keys()
        .all(|agent_id| !assignments.contains_key(agent_id)));
    assert!(elapsed < PLACEMENT_BUDGET, "placement took {elapsed:?}");
}
