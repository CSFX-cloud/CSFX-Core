use std::sync::Arc;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use axum::Router;
use http_body_util::BodyExt;
use scheduler::models::workload::CreateWorkloadRequest;
use scheduler::server::{create_router, AppState};
use scheduler::services::scheduler::SchedulerService;
use sea_orm::{ActiveModelTrait, ActiveValue::Set, Database, DatabaseConnection};
use serde_json::{json, Value};
use tokio::sync::RwLock;
use tower::ServiceExt;
use uuid::Uuid;

pub async fn router() -> Router {
    rustls::crypto::ring::default_provider()
        .install_default()
        .ok();
    let db = migrated_database().await;
    let scheduler = Arc::new(SchedulerService::new(db.clone()));
    create_router(AppState { db, scheduler })
}

pub fn unplaceable_request(name: &str) -> Value {
    json!({
        "name": name,
        "image": "nginx:latest",
        "cpu_millicores": 1,
        "memory_bytes": i64::MAX / 4,
        "disk_bytes": 1
    })
}

pub fn unique_name(prefix: &str) -> String {
    format!("{}-{}", prefix, Uuid::new_v4().simple())
}

pub async fn call_page(app: &Router, uri: &str) -> (StatusCode, Value, Option<String>) {
    let request = Request::builder().uri(uri).body(Body::empty()).unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let cursor = response
        .headers()
        .get("x-next-cursor")
        .map(|value| value.to_str().unwrap().to_string());
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        cursor,
    )
}

pub async fn create_pending_workload(app: &Router) -> String {
    insert_agent(&migrated_database().await).await;
    let (status, created) = call(
        app,
        Method::POST,
        "/workloads",
        Some(unplaceable_request(&unique_name("wl"))),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    created["workload_id"].as_str().unwrap().to_string()
}

pub async fn find_workload(app: &Router, id: &str) -> Value {
    let (_, listed) = call(app, Method::GET, "/workloads", None).await;
    listed
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["id"] == id)
        .cloned()
        .expect("workload must be listed")
}

static PLACEMENT_GATE: RwLock<()> = RwLock::const_new(());

pub struct Placing {
    pub service: SchedulerService,
    pub db: DatabaseConnection,
    _gate: Box<dyn Send>,
}

async fn placing_with(gate: Box<dyn Send>) -> Placing {
    rustls::crypto::ring::default_provider()
        .install_default()
        .ok();
    let db = migrated_database().await;
    let service = SchedulerService::new(db.clone());
    insert_agent(&db).await;
    Placing {
        service,
        db,
        _gate: gate,
    }
}

pub async fn placing() -> Placing {
    placing_with(Box::new(PLACEMENT_GATE.read().await)).await
}

pub async fn placing_exclusive() -> Placing {
    placing_with(Box::new(PLACEMENT_GATE.write().await)).await
}

pub async fn insert_agent(db: &DatabaseConnection) -> Uuid {
    insert_agent_with_role(db, "worker").await
}

pub async fn insert_agent_with_role(db: &DatabaseConnection, role: &str) -> Uuid {
    let id = Uuid::new_v4();
    let now = chrono::Utc::now().naive_utc();
    entity::entities::agents::ActiveModel {
        id: Set(id),
        name: Set(unique_name("agent")),
        hostname: Set(unique_name("host")),
        ip_address: Set(None),
        agent_version: Set("test".to_string()),
        os_type: Set("linux".to_string()),
        os_version: Set("test".to_string()),
        architecture: Set("x86_64".to_string()),
        status: Set("Online".to_string()),
        last_heartbeat: Set(Some(now)),
        registered_at: Set(now),
        updated_at: Set(None),
        organization_id: Set(None),
        tags: Set(None),
        capabilities: Set(None),
        public_key_pem: Set(None),
        wg_public_key: Set(None),
        wg_endpoint: Set(None),
        wg_tunnel_ip: Set(None),
        kvm_capable: Set(true),
        ssh_host_key: Set(None),
        cordoned: Set(false),
        maintenance_until: Set(None),
        role: Set(role.to_string()),
        machine_id: Set(None),
        cpu_overcommit_ratio: Set(1.0),
        memory_overcommit_ratio: Set(1.0),
        disk_overcommit_ratio: Set(1.0),
        ..Default::default()
    }
    .insert(db)
    .await
    .expect("agent must be inserted");
    entity::entities::agent_metrics::ActiveModel {
        id: Set(Uuid::new_v4()),
        agent_id: Set(id),
        timestamp: Set(now),
        cpu_cores: Set(Some(1000)),
        memory_total_bytes: Set(Some(1 << 40)),
        disk_total_bytes: Set(Some(1 << 46)),
        ..Default::default()
    }
    .insert(db)
    .await
    .expect("agent metrics must be inserted");
    id
}

const CIDR_INSERT_ATTEMPTS: usize = 64;

fn resource_group_model(cidr: String) -> entity::entities::resource_groups::ActiveModel {
    entity::entities::resource_groups::ActiveModel {
        id: Set(Uuid::new_v4()),
        organization_id: Set(Uuid::new_v4()),
        name: Set(unique_name("rg")),
        description: Set(None),
        internal_cidr: Set(cidr),
        status: Set("active".to_string()),
        icon: Set("box".to_string()),
        color: Set("blue".to_string()),
        pinned: Set(false),
        icon_image: Set(None),
        icon_image_mime: Set(None),
        preview_url: Set(None),
        created_at: Set(chrono::Utc::now().naive_utc()),
        updated_at: Set(None),
        ..Default::default()
    }
}

pub async fn insert_resource_group() -> Uuid {
    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL must be set");
    let separator = if url.contains('?') { '&' } else { '?' };
    let relaxed = Database::connect(&format!(
        "{url}{separator}options=-c%20session_replication_role%3Dreplica"
    ))
    .await
    .expect("database must be reachable");
    for _ in 0..CIDR_INSERT_ATTEMPTS {
        let bytes = Uuid::new_v4().into_bytes();
        let cidr = format!("10.{}.{}.0/24", bytes[0], bytes[1]);
        match resource_group_model(cidr).insert(&relaxed).await {
            Ok(group) => return group.id,
            Err(error)
                if matches!(
                    error.sql_err(),
                    Some(sea_orm::SqlErr::UniqueConstraintViolation(_))
                ) => {}
            Err(error) => panic!("resource group must be inserted: {error}"),
        }
    }
    panic!("no free resource group cidr after {CIDR_INSERT_ATTEMPTS} attempts");
}

pub fn small_request(name: &str) -> CreateWorkloadRequest {
    serde_json::from_value(json!({
        "name": name,
        "image": "nginx:latest",
        "cpu_millicores": 10,
        "memory_bytes": 1048576,
        "disk_bytes": 1048576
    }))
    .expect("request must deserialize")
}

pub async fn insert_volume(
    db: &DatabaseConnection,
    attached_agent: Option<Uuid>,
    attached_workload: Option<Uuid>,
) -> Uuid {
    let id = Uuid::new_v4();
    entity::entities::volumes::ActiveModel {
        id: Set(id),
        name: Set(unique_name("vol")),
        size_gb: Set(1),
        pool: Set("test".to_string()),
        image_name: Set(unique_name("image")),
        status: Set(if attached_agent.is_some() {
            "in_use"
        } else {
            "available"
        }
        .to_string()),
        attached_to_agent: Set(attached_agent),
        attached_to_workload: Set(attached_workload),
        mapped_device: Set(None),
        organization_id: Set(None),
        resource_group_id: Set(None),
        managed_service_id: Set(None),
        created_at: Set(chrono::Utc::now().naive_utc()),
        updated_at: Set(None),
        ..Default::default()
    }
    .insert(db)
    .await
    .expect("volume must be inserted");
    id
}

pub fn request_with_volumes(name: &str, volume_ids: &[Uuid]) -> CreateWorkloadRequest {
    let mut request = small_request(name);
    request.volume_mounts = serde_json::from_value(json!(volume_ids
        .iter()
        .map(|id| json!({"volume_id": id, "mount_path": "/data"}))
        .collect::<Vec<_>>()))
    .unwrap();
    request
}

pub async fn insert_volume_in_group(db: &DatabaseConnection, group: Option<Uuid>) -> Uuid {
    let id = insert_volume(db, None, None).await;
    entity::entities::volumes::ActiveModel {
        id: Set(id),
        resource_group_id: Set(group),
        managed_service_id: Set(None),
        ..Default::default()
    }
    .update(db)
    .await
    .expect("volume must be updated");
    id
}

pub async fn insert_local_volume(db: &DatabaseConnection) -> Uuid {
    let id = insert_volume(db, None, None).await;
    entity::entities::volumes::ActiveModel {
        id: Set(id),
        node_local: Set(true),
        ..Default::default()
    }
    .update(db)
    .await
    .expect("volume must be updated");
    id
}

pub async fn insert_bucket_in_group(db: &DatabaseConnection, group: Option<Uuid>) -> Uuid {
    let id = Uuid::new_v4();
    entity::entities::buckets::ActiveModel {
        id: Set(id),
        name: Set(unique_name("bucket")),
        garage_bucket_id: Set(None),
        global_alias: Set(unique_name("alias")),
        exposure: Set("private".to_string()),
        quota_max_size: Set(None),
        quota_max_objects: Set(None),
        status: Set("active".to_string()),
        master_key_id: Set(None),
        master_key_secret_encrypted: Set(None),
        organization_id: Set(None),
        resource_group_id: Set(group),
        managed_service_id: Set(None),
        created_at: Set(chrono::Utc::now().naive_utc()),
        updated_at: Set(None),
    }
    .insert(db)
    .await
    .expect("bucket must be inserted");
    id
}

pub use test_support::call;

pub async fn migrated_database() -> DatabaseConnection {
    unsafe { std::env::set_var(shared::env_secrets::KEY_VARIABLE, "11".repeat(32)) };
    test_support::migrated_database().await
}
