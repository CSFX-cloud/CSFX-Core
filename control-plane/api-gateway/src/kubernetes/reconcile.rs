use entity::{
    entities::{managed_services, resource_groups, services, volumes},
    Services,
};
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};
use serde_json::{json, Value};
use shared::managed_service_status as status;
use std::collections::HashSet;
use uuid::Uuid;

use super::config::{self, API_PORT, SUPERVISOR_PORT};
use super::pki;
use super::plan::{desired_nodes, plan, DesiredNode, ObservedNode, Plan};
use super::spec::{ClusterSpec, Mode};
use crate::managed_services::children::{
    create_node, create_vault, delete_node, delete_volume, has_vault, load_children, random_secret,
    ready_volume, Children,
};
use crate::managed_services::{outcome, Outcome};
use crate::routes::services::{create_in_group, CreateServiceRequest, ServicePort};
use crate::AppState;

const TOKEN_SECRET: &str = "join-token";
const DATA_MOUNT: &str = "/var/lib/rancher";
const ROOT_DISK_BYTES: i64 = 10 << 30;

fn server_selector(service_id: Uuid) -> String {
    format!("k8s-{}-server", service_id.simple())
}

fn cluster_secrets(name: &str) -> anyhow::Result<Vec<(&'static str, String)>> {
    let server = pki::new_authority(&format!("{name}-server-ca"))?;
    let client = pki::new_authority(&format!("{name}-client-ca"))?;
    Ok(vec![
        (TOKEN_SECRET, random_secret()),
        (pki::SERVER_CA, server.certificate_pem),
        (pki::SERVER_CA_KEY, server.key_pem),
        (pki::CLIENT_CA, client.certificate_pem),
        (pki::CLIENT_CA_KEY, client.key_pem),
    ])
}

async fn ensure_secrets(state: &AppState, cluster: &managed_services::Model) -> anyhow::Result<()> {
    if has_vault(state, cluster.id).await? {
        return Ok(());
    }
    let secrets = cluster_secrets(&cluster.name)?;
    create_vault(state, cluster, format!("k8s-{}", cluster.name), secrets).await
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
        delete_node(state, node.id).await?;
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
        return Ok(outcome(&cluster.status, &steps.progress()));
    }
    remove_surplus(state, cluster, &spec, &steps, &children).await?;
    for node in &steps.create {
        if let Some(volume) =
            ready_volume(state, cluster, &node.name, node.size.disk_gb, &children).await?
        {
            let body = workload_body(cluster, &spec, node, &image, &vip, volume);
            create_node(state, cluster, body).await?;
        }
    }
    Ok(outcome(&cluster.status, &steps.progress()))
}
