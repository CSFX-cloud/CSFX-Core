use chrono::Utc;
use entity::{
    entities::{managed_services, resource_groups, services, vaults, volumes, workloads},
    Services, Vaults, Volumes, Workloads,
};
use reqwest::{Method, StatusCode};
use sea_orm::{ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, QueryFilter};
use serde_json::{json, Value};
use shared::managed_service_status as status;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

use super::config::{self, API_PORT, SUPERVISOR_PORT};
use super::pki;
use super::plan::{desired_nodes, plan, DesiredNode, ObservedNode, Plan};
use super::spec::{ClusterSpec, Mode};
use crate::managed_services::Outcome;
use crate::routes::services::{create_in_group, CreateServiceRequest, ServicePort};
use crate::service_client::Service;
use crate::vault_store::{self, SecretWrite};
use crate::{vault_service, AppState};

const TOKEN_SECRET: &str = "join-token";
const DATA_MOUNT: &str = "/var/lib/rancher";
const ROOT_DISK_BYTES: i64 = 10 << 30;

fn server_selector(service_id: Uuid) -> String {
    format!("k8s-{}-server", service_id.simple())
}

async fn call(
    state: &AppState,
    target: Service,
    method: Method,
    path: &str,
    body: Value,
) -> anyhow::Result<Value> {
    let (code, response) = state
        .service_client
        .call_json(target, method, path, Some(body))
        .await?;
    if !code.is_success() {
        let message = response
            .as_ref()
            .and_then(|body| body["error"].as_str())
            .unwrap_or("request rejected");
        anyhow::bail!("{path} failed status={code} {message}");
    }
    Ok(response.unwrap_or(Value::Null))
}

fn join_token() -> String {
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}

fn cluster_secrets(name: &str) -> anyhow::Result<[(&'static str, String); 5]> {
    let server = pki::new_authority(&format!("{name}-server-ca"))?;
    let client = pki::new_authority(&format!("{name}-client-ca"))?;
    Ok([
        (TOKEN_SECRET, join_token()),
        (pki::SERVER_CA, server.certificate_pem),
        (pki::SERVER_CA_KEY, server.key_pem),
        (pki::CLIENT_CA, client.certificate_pem),
        (pki::CLIENT_CA_KEY, client.key_pem),
    ])
}

async fn ensure_secrets(state: &AppState, cluster: &managed_services::Model) -> anyhow::Result<()> {
    if Vaults::find_by_id(cluster.id)
        .one(&state.db_conn)
        .await?
        .is_some()
    {
        return Ok(());
    }
    let bao = vault_service::openbao(state)?;
    let vault = vaults::Model {
        id: cluster.id,
        resource_group_id: cluster.resource_group_id,
        name: format!("k8s-{}", cluster.name),
        sealed: false,
        soft_delete_days: 0,
        created_at: Utc::now().naive_utc(),
    };
    for (name, value) in cluster_secrets(&cluster.name)? {
        let secret = SecretWrite {
            value,
            expires_at: None,
        };
        vault_store::write_secret(bao, vault_service::scope_of(&vault), name, &secret).await?;
    }
    vaults::ActiveModel {
        id: Set(vault.id),
        resource_group_id: Set(vault.resource_group_id),
        name: Set(vault.name),
        sealed: Set(false),
        soft_delete_days: Set(vault.soft_delete_days),
        created_at: Set(vault.created_at),
    }
    .insert(&state.db_conn)
    .await?;
    Ok(())
}

async fn ensure_endpoint(
    state: &AppState,
    group: &resource_groups::Model,
    cluster: &managed_services::Model,
) -> anyhow::Result<String> {
    let existing = Services::find()
        .filter(services::Column::ManagedServiceId.eq(cluster.id))
        .one(&state.db_conn)
        .await?;
    if let Some(service) = existing {
        return Ok(service.vip);
    }
    let request = CreateServiceRequest {
        name: cluster.name.clone(),
        selector: server_selector(cluster.id),
        ports: [API_PORT, SUPERVISOR_PORT]
            .map(|port| ServicePort {
                port,
                target_port: port,
            })
            .to_vec(),
        health_path: None,
    };
    create_in_group(
        &state.db_conn,
        group.id,
        &group.internal_cidr,
        request,
        Some(cluster.id),
    )
    .await
    .map(|service| service.vip)
    .map_err(|(code, body)| anyhow::anyhow!("service address failed status={code} {}", body.0))
}

struct Children {
    workloads: Vec<workloads::Model>,
    volumes: HashMap<String, volumes::Model>,
}

async fn load_children(state: &AppState, cluster_id: Uuid) -> anyhow::Result<Children> {
    let workloads = Workloads::find()
        .filter(workloads::Column::ManagedServiceId.eq(cluster_id))
        .all(&state.db_conn)
        .await?;
    let volumes = Volumes::find()
        .filter(volumes::Column::ManagedServiceId.eq(cluster_id))
        .all(&state.db_conn)
        .await?
        .into_iter()
        .map(|volume| (volume.name.clone(), volume))
        .collect();
    Ok(Children { workloads, volumes })
}

async fn delete_volume(state: &AppState, volume_id: Uuid) -> anyhow::Result<()> {
    let path = format!("/volumes/{volume_id}");
    let (code, _) = state
        .service_client
        .call_json(Service::VolumeManager, Method::DELETE, &path, None)
        .await?;
    if !code.is_success() && code != StatusCode::NOT_FOUND && code != StatusCode::CONFLICT {
        anyhow::bail!("{path} failed status={code}");
    }
    Ok(())
}

async fn create_volume(
    state: &AppState,
    cluster: &managed_services::Model,
    node: &DesiredNode,
) -> anyhow::Result<()> {
    let body = json!({
        "name": node.name,
        "size_gb": node.size.disk_gb,
        "resource_group_id": cluster.resource_group_id,
        "managed_service_id": cluster.id,
    });
    let created = call(
        state,
        Service::VolumeManager,
        Method::POST,
        "/volumes",
        body,
    )
    .await?;
    let id = created_id(&created, "id")?;
    let owned = Volumes::find_by_id(id)
        .one(&state.db_conn)
        .await?
        .is_some_and(|volume| volume.managed_service_id == Some(cluster.id));
    if owned {
        return Ok(());
    }
    delete_volume(state, id).await?;
    anyhow::bail!("volume manager does not support managed services yet")
}

async fn ready_volume<'a>(
    state: &AppState,
    cluster: &managed_services::Model,
    node: &DesiredNode,
    children: &'a Children,
) -> anyhow::Result<Option<&'a volumes::Model>> {
    let Some(volume) = children.volumes.get(&node.name) else {
        create_volume(state, cluster, node).await?;
        return Ok(None);
    };
    match volume.status.as_str() {
        "available" => Ok(Some(volume)),
        "error" => delete_volume(state, volume.id).await.map(|()| None),
        _ => Ok(None),
    }
}

fn created_id(response: &Value, field: &str) -> anyhow::Result<Uuid> {
    response[field]
        .as_str()
        .and_then(|id| Uuid::parse_str(id).ok())
        .ok_or_else(|| anyhow::anyhow!("create response lacks {field}"))
}

async fn create_node(
    state: &AppState,
    cluster: &managed_services::Model,
    body: Value,
) -> anyhow::Result<()> {
    let created = call(state, Service::Scheduler, Method::POST, "/workloads", body).await?;
    let id = created_id(&created, "workload_id")?;
    let owned = Workloads::find_by_id(id)
        .one(&state.db_conn)
        .await?
        .is_some_and(|workload| workload.managed_service_id == Some(cluster.id));
    if owned {
        return Ok(());
    }
    crate::routes::ingress_gateways::remove_workload(state, id)
        .await
        .map_err(|(code, _)| anyhow::anyhow!("node delete failed status={code}"))?;
    anyhow::bail!("scheduler does not support managed services yet")
}

fn node_env(
    cluster: &managed_services::Model,
    spec: &ClusterSpec,
    node: &DesiredNode,
    vip: &str,
) -> Value {
    let secret = |name: &str| format!("vault://{}/{name}", cluster.id);
    let mut env = json!({
        "CSFX_GUEST_PROFILE": "node",
        "CSFX_RKE2_ROLE": if node.is_server() { "server" } else { "agent" },
        "CSFX_RKE2_CONFIG": config::render(spec, node, vip),
        "CSFX_RKE2_TOKEN": secret(TOKEN_SECRET),
    });
    if node.is_server() {
        env["CSFX_RKE2_SERVER_CA"] = secret(pki::SERVER_CA).into();
        env["CSFX_RKE2_SERVER_CA_KEY"] = secret(pki::SERVER_CA_KEY).into();
        env["CSFX_RKE2_CLIENT_CA"] = secret(pki::CLIENT_CA).into();
        env["CSFX_RKE2_CLIENT_CA_KEY"] = secret(pki::CLIENT_CA_KEY).into();
    }
    env
}

fn workload_body(
    cluster: &managed_services::Model,
    spec: &ClusterSpec,
    node: &DesiredNode,
    image: &str,
    vip: &str,
    volume: &volumes::Model,
) -> Value {
    let data_bytes = i64::from(node.size.disk_gb) << 30;
    let server = node.is_server();
    json!({
        "name": node.name,
        "image": image,
        "cpu_millicores": node.size.cpu_millicores,
        "memory_bytes": node.size.memory_bytes,
        "disk_bytes": if volume.node_local { data_bytes } else { ROOT_DISK_BYTES },
        "env_vars": node_env(cluster, spec, node, vip),
        "volume_mounts": [{ "volume_id": volume.id, "mount_path": DATA_MOUNT }],
        "resource_group_id": cluster.resource_group_id,
        "managed_service_id": cluster.id,
        "spread_key": if server { server_selector(cluster.id) } else { format!("k8s-{}-{}", cluster.id.simple(), node.pool) },
        "topology_spread": if server { "hard" } else { "soft" },
        "restart_policy": "always",
        "runtime_class": "firecracker",
    })
}

async fn remove_surplus(
    state: &AppState,
    cluster: &managed_services::Model,
    spec: &ClusterSpec,
    steps: &Plan,
    children: &Children,
) -> anyhow::Result<()> {
    for node in &steps.remove {
        crate::routes::ingress_gateways::remove_workload(state, node.id)
            .await
            .map_err(|(code, _)| anyhow::anyhow!("node delete failed status={code}"))?;
    }
    let wanted: HashSet<String> = desired_nodes(&cluster.name, spec)
        .into_iter()
        .map(|node| node.name)
        .collect();
    for (name, volume) in &children.volumes {
        if !wanted.contains(name) {
            delete_volume(state, volume.id).await?;
        }
    }
    Ok(())
}

pub fn outcome(previous: &str, steps: &Plan) -> Outcome {
    let complete = steps.ready == steps.desired && steps.remove.is_empty();
    let settled = [status::RUNNING, status::DEGRADED, status::UPDATING].contains(&previous);
    let state = match (complete, steps.failed > 0, settled) {
        (true, _, _) => status::RUNNING,
        (false, true, _) => status::DEGRADED,
        (false, false, true) => status::UPDATING,
        (false, false, false) => status::PROVISIONING,
    };
    Outcome {
        status: state,
        reason: (!complete).then(|| format!("{}/{} nodes running", steps.ready, steps.desired)),
    }
}

pub async fn run(
    state: &AppState,
    group: &resource_groups::Model,
    cluster: &managed_services::Model,
) -> anyhow::Result<Outcome> {
    let spec: ClusterSpec = serde_json::from_value(cluster.spec.clone())?;
    let image = super::images()
        .remove(&spec.version)
        .ok_or_else(|| anyhow::anyhow!("no node image for version {}", spec.version))?;
    ensure_secrets(state, cluster).await?;
    let vip = ensure_endpoint(state, group, cluster).await?;
    let children = load_children(state, cluster.id).await?;
    let observed: Vec<ObservedNode> = children
        .workloads
        .iter()
        .map(|workload| ObservedNode {
            id: workload.id,
            name: workload.name.clone(),
            status: workload.status.clone(),
        })
        .collect();
    let steps = plan(&cluster.name, &spec, &observed);
    let bootstrapped = spec.mode == Mode::Unmanaged && cluster.status != status::PROVISIONING;
    if bootstrapped {
        return Ok(outcome(&cluster.status, &steps));
    }
    remove_surplus(state, cluster, &spec, &steps, &children).await?;
    for node in &steps.create {
        if let Some(volume) = ready_volume(state, cluster, node, &children).await? {
            let body = workload_body(cluster, &spec, node, &image, &vip, volume);
            create_node(state, cluster, body).await?;
        }
    }
    Ok(outcome(&cluster.status, &steps))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn steps(ready: usize, desired: usize, failed: usize) -> Plan {
        Plan {
            create: Vec::new(),
            remove: Vec::new(),
            ready,
            failed,
            desired,
        }
    }

    #[test]
    fn status_follows_node_readiness_and_history() {
        assert_eq!(
            outcome("provisioning", &steps(0, 3, 0)).status,
            "provisioning"
        );
        assert_eq!(outcome("provisioning", &steps(3, 3, 0)).status, "running");
        assert_eq!(outcome("running", &steps(2, 3, 0)).status, "updating");
        assert_eq!(outcome("running", &steps(2, 3, 1)).status, "degraded");
    }
}
