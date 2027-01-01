use entity::{
    entities::{buckets, managed_services, resource_groups, services, volumes, workloads},
    Services,
};
use reqwest::Method;
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};
use serde_json::{json, Value};
use uuid::Uuid;

use super::backup_storage::{self, bucket_of, create_key, ensure_bucket, restore_source};
use super::spec::{DatabaseSpec, Restore, Tier};
use super::{domain, secrets, server_identity};
use crate::managed_services::children::{
    call, create_node, create_vault, has_vault, ready_volume, Children,
};
use crate::routes::services::{create_in_group, CreateServiceRequest, ServicePort};
use crate::service_client::Service;
use crate::zone_cert::IssuedCertificate;
use crate::{vault_service, AppState};

const DATA_MOUNT: &str = "/var/lib/csfx-db";
const ROOT_DISK_BYTES: i64 = 8 << 30;
const BYTES_PER_MB: i64 = 1 << 20;
const PROXY_PRIMARY_PORT: u16 = 5000;
const PROXY_REPLICA_PORT: u16 = 5001;

pub struct Foundation {
    pub image: String,
    pub identity: IssuedCertificate,
    pub bucket: Option<buckets::Model>,
    pub restore_bucket: Option<buckets::Model>,
}

fn selector(service_id: Uuid) -> String {
    format!("db-{}", service_id.simple())
}

async fn ensure_endpoint(
    state: &AppState,
    group: &resource_groups::Model,
    service: &managed_services::Model,
) -> anyhow::Result<()> {
    let existing = Services::find()
        .filter(services::Column::ManagedServiceId.eq(service.id))
        .one(&state.db_conn)
        .await?;
    if existing.is_some() {
        return Ok(());
    }
    let ports = [
        (secrets::PRIMARY_PORT, PROXY_PRIMARY_PORT),
        (secrets::REPLICA_PORT, PROXY_REPLICA_PORT),
    ];
    let request = CreateServiceRequest {
        name: service.name.clone(),
        selector: selector(service.id),
        ports: ports
            .map(|(port, target_port)| ServicePort { port, target_port })
            .to_vec(),
        health_path: None,
    };
    create_in_group(
        &state.db_conn,
        group.id,
        &group.internal_cidr,
        request,
        Some(service.id),
    )
    .await
    .map_err(|(code, body)| {
        anyhow::anyhow!("service address failed status={code} {}", body.0["error"])
    })?;
    Ok(())
}

async fn ensure_secrets(
    state: &AppState,
    service: &managed_services::Model,
    spec: &DatabaseSpec,
    bucket: Option<&buckets::Model>,
) -> anyhow::Result<()> {
    if has_vault(state, service.id).await? {
        return Ok(());
    }
    let backup = match bucket {
        Some(bucket) => Some(
            create_key(
                state,
                bucket.id,
                format!("database-{}", service.id),
                "readwrite",
            )
            .await?,
        ),
        None => None,
    };
    let restore = match &spec.restore {
        Some(restore) => Some(restore_source(state, service, restore).await?),
        None => None,
    };
    let root_ca = vault_service::openbao(state)?.root_ca_pem();
    let generated = secrets::generate(service, spec, root_ca, backup, restore)?;
    create_vault(state, service, format!("db-{}", service.name), generated).await
}

async fn restore_bucket(
    state: &AppState,
    restore: Option<&Restore>,
) -> anyhow::Result<Option<buckets::Model>> {
    match restore {
        Some(restore) => bucket_of(state, restore.source_id).await,
        None => Ok(None),
    }
}

pub async fn ensure_foundation(
    state: &AppState,
    group: &resource_groups::Model,
    service: &managed_services::Model,
    spec: &DatabaseSpec,
) -> anyhow::Result<Foundation> {
    let image = super::images()
        .remove(&spec.version)
        .ok_or_else(|| anyhow::anyhow!("no database image for version {}", spec.version))?;
    ensure_endpoint(state, group, service).await?;
    let bucket = match spec.backup_retention_days {
        0 => None,
        _ => Some(ensure_bucket(state, service).await?),
    };
    ensure_secrets(state, service, spec, bucket.as_ref()).await?;
    let identity = server_identity::ensure(state, service).await?;
    let restore_bucket = restore_bucket(state, spec.restore.as_ref()).await?;
    Ok(Foundation {
        image,
        identity,
        bucket,
        restore_bucket,
    })
}

fn node_config(
    service: &managed_services::Model,
    spec: &DatabaseSpec,
    foundation: &Foundation,
    node: &str,
) -> Value {
    let stored = foundation.bucket.is_some() || foundation.restore_bucket.is_some();
    let group_id = service.resource_group_id;
    let mut config = json!({
        "cluster": service.name,
        "node": node,
        "domain": domain(group_id),
        "initial_nodes": spec.initial_nodes(),
        "synchronous": spec.synchronous,
        "pooler": spec.pooler,
        "memory_mb": spec.size.memory_bytes / BYTES_PER_MB,
        "disk_gb": spec.size.disk_gb,
        "retention_days": spec.backup_retention_days,
        "database": spec.database,
        "owner": spec.owner,
        "storage_host": stored.then(|| backup_storage::storage_host(group_id)),
        "storage_region": stored.then_some(backup_storage::REGION),
        "bucket": foundation.bucket.as_ref().map(|bucket| &bucket.global_alias),
    });
    if let (Some(restore), Some(bucket)) = (&spec.restore, &foundation.restore_bucket) {
        config["restore_bucket"] = json!(bucket.global_alias);
        config["restore_time"] = json!(restore
            .target_time
            .format("%Y-%m-%d %H:%M:%S%.6f+00")
            .to_string());
    }
    config
}

fn node_env(
    service: &managed_services::Model,
    spec: &DatabaseSpec,
    foundation: &Foundation,
    node: &str,
) -> Value {
    let mut env = json!({
        "CSFX_DB_CONFIG": node_config(service, spec, foundation, node).to_string(),
    });
    let mut bind = |variable: &str, name: &str| {
        env[format!("CSFX_DB_{variable}")] = json!(format!("vault://{}/{name}", service.id));
    };
    bind("SERVER_CA", secrets::AUTHORITY);
    bind("SERVER_IDENTITY", secrets::SERVER_IDENTITY);
    bind("CA", secrets::NODE_AUTHORITY);
    bind("CERTIFICATE", secrets::CERTIFICATE);
    bind("KEY", secrets::KEY);
    bind("OWNER_PASSWORD", secrets::OWNER_PASSWORD);
    bind("REPLICATION_PASSWORD", secrets::REPLICATION_PASSWORD);
    bind("REWIND_PASSWORD", secrets::REWIND_PASSWORD);
    if foundation.bucket.is_some() {
        bind("BACKUP_KEY", secrets::BACKUP_KEY);
        bind("BACKUP_SECRET", secrets::BACKUP_SECRET);
        bind("BACKUP_CIPHER", secrets::BACKUP_CIPHER);
    }
    if foundation.restore_bucket.is_some() {
        bind("RESTORE_KEY", secrets::RESTORE_KEY);
        bind("RESTORE_SECRET", secrets::RESTORE_SECRET);
        bind("RESTORE_CIPHER", secrets::RESTORE_CIPHER);
    }
    env
}

fn workload_body(
    service: &managed_services::Model,
    spec: &DatabaseSpec,
    foundation: &Foundation,
    node: &str,
    volume: &volumes::Model,
) -> Value {
    let data_bytes = i64::from(spec.size.disk_gb) << 30;
    json!({
        "name": node,
        "service_name": node,
        "image": foundation.image,
        "cpu_millicores": spec.size.cpu_millicores,
        "memory_bytes": spec.size.memory_bytes,
        "disk_bytes": if volume.node_local { data_bytes } else { ROOT_DISK_BYTES },
        "env_vars": node_env(service, spec, foundation, node),
        "volume_mounts": [{ "volume_id": volume.id, "mount_path": DATA_MOUNT }],
        "resource_group_id": service.resource_group_id,
        "managed_service_id": service.id,
        "spread_key": selector(service.id),
        "topology_spread": if spec.tier == Tier::Ha { "hard" } else { "soft" },
        "restart_policy": "always",
        "runtime_class": "firecracker",
    })
}

pub fn is_outdated(
    spec: &DatabaseSpec,
    image: &str,
    workload: &workloads::Model,
    volume: Option<&volumes::Model>,
) -> bool {
    workload.cpu_millicores != spec.size.cpu_millicores
        || workload.memory_bytes != spec.size.memory_bytes
        || workload.image != image
        || volume.is_some_and(|volume| volume.size_gb < spec.size.disk_gb)
}

pub async fn start_node(
    state: &AppState,
    service: &managed_services::Model,
    spec: &DatabaseSpec,
    foundation: &Foundation,
    node: &str,
    children: &Children,
) -> anyhow::Result<()> {
    let size = spec.size.disk_gb;
    let Some(volume) = ready_volume(state, service, node, size, children).await? else {
        return Ok(());
    };
    if volume.size_gb < size {
        let path = format!("/volumes/{}/resize", volume.id);
        let body = json!({ "size_gb": size });
        call(state, Service::VolumeManager, Method::POST, &path, body).await?;
    }
    let body = workload_body(service, spec, foundation, node, volume);
    create_node(state, service, body).await
}
