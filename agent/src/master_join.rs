use anyhow::{bail, Context, Result};
use std::fs::{OpenOptions, Permissions};
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;
use std::time::Duration;
use tokio::process::Command;
use tokio::time::sleep;
use tracing::{info, warn};

use crate::client::{ApiClient, ClusterVip, JoinPlan};
use crate::cluster_secrets::{self, ClusterSecrets, NodeCertificate};
use crate::{config, pki};

const PENDING_MARKER: &str = "/etc/csfx/master-join-pending";
const PROMOTE_MARKER: &str = "/etc/csfx/master-join-promote";
const SETUP_DONE_FILE: &str = "/var/lib/csfx-data/csfx/.setup-complete";
const CA_CERT_PATH: &str = "/etc/csfx/ca.crt";
const OPENBAO_PEERS_PATH: &str = "/etc/csfx/openbao-peers";
const OPENBAO_TLS_DIR: &str = "/var/lib/csfx-data/openbao/tls";
const ETCD_PEER_MATERIAL_PATHS: [&str; 5] = [
    "/etc/csfx/etcd-peer-ca.crt",
    "/etc/csfx/etcd-peer-ca.key",
    "/etc/csfx/etcd-peer.crt",
    "/etc/csfx/etcd-peer.crt.sans",
    "/etc/csfx/etcd-peer.key",
];
const CP_ENV_PATH: &str = "/etc/csfx/cp.env";
const GARAGE_ENV_PATH: &str = "/etc/csfx/garage.env";
const CEPH_ENV_PATH: &str = "/etc/csfx/ceph.env";
pub(crate) const CLUSTER_ENV_PATH: &str = "/etc/csfx/cluster.env";
const ETCD_JOIN_ENV_PATH: &str = "/etc/csfx/etcd-join.env";
const PATRONI_SUPERUSER_PATH: &str = "/etc/csfx/patroni-superuser-password";
const PATRONI_REPLICATION_PATH: &str = "/etc/csfx/patroni-replication-password";
const PATRONI_GROUP: &str = "patroni";
const OPENBAO_SEAL_KEY_PATH: &str = "/etc/csfx/openbao-seal-key";
const OPENBAO_ROLE_ID_PATH: &str = "/etc/csfx/openbao-role-id";
const OPENBAO_SECRET_ID_PATH: &str = "/etc/csfx/openbao-secret-id";
const OPENBAO_REGISTRY_ROLE_ID_PATH: &str = "/etc/csfx/openbao-registry-role-id";
const OPENBAO_REGISTRY_SECRET_ID_PATH: &str = "/etc/csfx/openbao-registry-secret-id";
const ETCD_DATA_DIR: &str = "/var/lib/etcd";
const LOCAL_STATE_DIRS: [&str; 6] = [
    ETCD_DATA_DIR,
    "/var/lib/patroni",
    "/var/lib/postgresql",
    "/var/lib/csfx-cp",
    "/var/lib/csfx-garage/meta",
    "/var/lib/csfx-garage/data",
];
const AGENT_JOIN_ENV_PATH: &str = "/etc/csfx/agent-join.env";
const GARAGE_HA_REPLICATION_FACTOR: u32 = 3;
const AGENT_UNIT: &str = "csfx-agent.service";
const ETCD_UNIT: &str = "etcd.service";
const CONTROL_PLANE_TARGET: &str = "csfx-cp.target";
const POLL_INTERVAL: Duration = Duration::from_secs(5);
const REGISTRATION_ATTEMPTS: u32 = 120;
const PROMOTE_ATTEMPTS: u32 = 180;

pub async fn run(gateway_url: &str) -> Result<()> {
    if Path::new(PENDING_MARKER).exists() {
        join(gateway_url).await?;
    }
    if Path::new(PROMOTE_MARKER).exists() {
        promote(gateway_url).await?;
    }
    Ok(())
}

pub(crate) async fn authenticated_client(gateway_url: &str) -> Result<ApiClient> {
    wait_for_registration().await?;
    let credentials = config::load_credentials().context("Failed to load credentials")?;
    let ca_pem = pki::AgentPki::load_ca_pem().context("Failed to load cluster CA")?;
    pki::client_identity::reload().context("Failed to load the agent client certificate")?;
    let client = ApiClient::new(gateway_url.to_string(), String::new(), None, Some(&ca_pem))?;
    Ok(client.with_api_key(credentials.api_key))
}

async fn wait_for_registration() -> Result<()> {
    for _ in 0..REGISTRATION_ATTEMPTS {
        if config::is_registered() && pki::AgentPki::load_ca_pem().is_ok() {
            return Ok(());
        }
        sleep(POLL_INTERVAL).await;
    }
    bail!("agent did not register in time")
}

async fn join(gateway_url: &str) -> Result<()> {
    let client = authenticated_client(gateway_url).await?;
    let plan = client.request_join_plan().await?;
    let material = cluster_secrets::fetch(&plan).await?;
    reset_local_control_plane()?;
    apply_trust(&plan)?;
    apply_secrets(&plan, &material.secrets).await?;
    write_node_certificate(OPENBAO_TLS_DIR, &material.node_certificate)?;
    write_file(PROMOTE_MARKER, "", 0o600)?;
    std::fs::remove_file(PENDING_MARKER).context("Failed to remove join marker")
}

async fn promote(gateway_url: &str) -> Result<()> {
    let client = authenticated_client(gateway_url).await?;
    start_fresh_etcd().await?;
    wait_for_promotion(&client).await?;
    info!("etcd member promoted to voter");
    start_unit(CONTROL_PLANE_TARGET).await?;
    std::fs::remove_file(PROMOTE_MARKER).context("Failed to remove promote marker")?;
    std::fs::remove_file(AGENT_JOIN_ENV_PATH).context("Failed to remove agent join env")?;
    systemctl("restart", AGENT_UNIT).await
}

async fn start_fresh_etcd() -> Result<()> {
    systemctl("stop", ETCD_UNIT).await?;
    clear_directory(ETCD_DATA_DIR)?;
    start_unit(ETCD_UNIT).await
}

async fn wait_for_promotion(client: &ApiClient) -> Result<()> {
    for _ in 0..PROMOTE_ATTEMPTS {
        if client.promote_master().await? {
            return Ok(());
        }
        sleep(POLL_INTERVAL).await;
    }
    bail!("etcd learner did not catch up in time")
}

fn reset_local_control_plane() -> Result<()> {
    for dir in LOCAL_STATE_DIRS {
        clear_directory(dir)?;
    }
    info!("discarded local control plane state of the previous standalone install");
    Ok(())
}

fn clear_directory(path: &str) -> Result<()> {
    let entries = match std::fs::read_dir(path) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err).with_context(|| format!("Failed to read {path}")),
    };
    for entry in entries {
        let entry_path = entry
            .with_context(|| format!("Failed to list {path}"))?
            .path();
        let removed = if entry_path.is_dir() {
            std::fs::remove_dir_all(&entry_path)
        } else {
            std::fs::remove_file(&entry_path)
        };
        removed.with_context(|| format!("Failed to remove {}", entry_path.display()))?;
    }
    Ok(())
}

fn apply_trust(plan: &JoinPlan) -> Result<()> {
    let ca_pem = pki::AgentPki::load_ca_pem().context("Failed to load cluster CA")?;
    write_file(CA_CERT_PATH, &ca_pem, 0o644)?;
    let peers = cluster_secrets::openbao_nodes(plan).join("\n");
    write_file(OPENBAO_PEERS_PATH, &format!("{peers}\n"), 0o644)?;
    remove_etcd_peer_material()
}

async fn apply_secrets(plan: &JoinPlan, secrets: &ClusterSecrets) -> Result<()> {
    write_file(CP_ENV_PATH, &render_cp_env(secrets), 0o600)?;
    write_file(
        GARAGE_ENV_PATH,
        &render_garage_env(secrets, plan.vip.as_ref()),
        0o600,
    )?;
    write_file(ETCD_JOIN_ENV_PATH, &render_etcd_env(plan), 0o600)?;
    apply_vip(plan.vip.as_ref())?;
    write_file(
        PATRONI_SUPERUSER_PATH,
        &secrets.patroni_superuser_password,
        0o640,
    )?;
    write_file(
        PATRONI_REPLICATION_PATH,
        &secrets.patroni_replication_password,
        0o640,
    )?;
    grant_group(
        PATRONI_GROUP,
        &[PATRONI_SUPERUSER_PATH, PATRONI_REPLICATION_PATH],
    )
    .await?;
    write_openbao_credentials(secrets)?;
    if let Some(ceph_env) = render_ceph_env(secrets) {
        write_file(CEPH_ENV_PATH, &ceph_env, 0o600)?;
    }
    write_file(SETUP_DONE_FILE, "", 0o600)
}

fn render_ceph_env(secrets: &ClusterSecrets) -> Option<String> {
    Some(format!(
        "CEPH_FSID={}\nCEPH_MON_SECRET={}\nCEPH_ADMIN_SECRET={}\n",
        secrets.ceph_fsid.as_deref()?,
        secrets.ceph_mon_secret.as_deref()?,
        secrets.ceph_admin_secret.as_deref()?
    ))
}

fn write_openbao_credentials(secrets: &ClusterSecrets) -> Result<()> {
    let files = [
        (OPENBAO_SEAL_KEY_PATH, &secrets.openbao_seal_key),
        (OPENBAO_ROLE_ID_PATH, &secrets.gateway_role_id),
        (OPENBAO_SECRET_ID_PATH, &secrets.gateway_secret_id),
        (OPENBAO_REGISTRY_ROLE_ID_PATH, &secrets.registry_role_id),
        (OPENBAO_REGISTRY_SECRET_ID_PATH, &secrets.registry_secret_id),
    ];
    for (path, value) in files {
        write_file(path, value, 0o600)?;
    }
    Ok(())
}

fn write_node_certificate(tls_dir: &str, certificate: &NodeCertificate) -> Result<()> {
    write_file(
        &format!("{tls_dir}/server.key"),
        &certificate.key_pem,
        0o600,
    )?;
    write_file(
        &format!("{tls_dir}/server.crt"),
        &certificate.chain_pem,
        0o644,
    )?;
    remove_if_present(&format!("{tls_dir}/server.crt.sans"))
}

fn apply_vip(vip: Option<&ClusterVip>) -> Result<()> {
    match vip {
        Some(vip) => write_file(CLUSTER_ENV_PATH, &render_cluster_env(vip), 0o644),
        None => Ok(()),
    }
}

async fn grant_group(group: &str, paths: &[&str]) -> Result<()> {
    let status = Command::new("chgrp")
        .arg(group)
        .args(paths)
        .status()
        .await
        .context("Failed to run chgrp")?;
    if !status.success() {
        bail!("chgrp failed group={group}");
    }
    Ok(())
}

async fn start_unit(unit: &str) -> Result<()> {
    systemctl("start", unit).await
}

pub(crate) async fn systemctl(action: &str, unit: &str) -> Result<()> {
    let status = Command::new("systemctl")
        .arg(action)
        .arg(unit)
        .status()
        .await
        .context("Failed to run systemctl")?;
    if !status.success() {
        warn!(action, unit, "systemctl action failed");
        bail!("systemctl {action} failed unit={unit}");
    }
    Ok(())
}

pub(crate) fn write_file(path: &str, contents: &str, mode: u32) -> Result<()> {
    if let Some(parent) = Path::new(path).parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("Failed to create {path} parent"))?;
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(mode)
        .open(path)
        .with_context(|| format!("Failed to open {path}"))?;
    file.write_all(contents.as_bytes())
        .with_context(|| format!("Failed to write {path}"))?;
    std::fs::set_permissions(path, Permissions::from_mode(mode))
        .with_context(|| format!("Failed to set permissions on {path}"))
}

fn remove_etcd_peer_material() -> Result<()> {
    ETCD_PEER_MATERIAL_PATHS
        .into_iter()
        .try_for_each(remove_if_present)
}

fn remove_if_present(path: &str) -> Result<()> {
    match std::fs::remove_file(path) {
        Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
            Err(err).with_context(|| format!("Failed to remove {path}"))
        }
        _ => Ok(()),
    }
}

fn render_cp_env(secrets: &ClusterSecrets) -> String {
    let optional: String = [
        ("CSFX_SECRET_KEY", &secrets.secret_key),
        ("CSFX_SITE_SECRET", &secrets.site_secret),
    ]
    .into_iter()
    .filter_map(|(name, value)| Some(format!("{name}={}\n", value.as_ref()?)))
    .collect();
    format!(
        "DATABASE_URL=postgres://csfx:{}@localhost:5432/csfx\nJWT_SECRET={}\nETCD_ENDPOINTS=http://localhost:2379\nGARAGE_ADMIN_TOKEN={}\nOBJECT_STORAGE_ENCRYPTION_KEY={}\n{optional}",
        secrets.db_password,
        secrets.jwt_secret,
        secrets.garage_admin_token,
        secrets.object_storage_encryption_key
    )
}

fn render_garage_env(secrets: &ClusterSecrets, vip: Option<&ClusterVip>) -> String {
    let replication = vip.map_or_else(String::new, |_| {
        format!("GARAGE_REPLICATION_FACTOR={GARAGE_HA_REPLICATION_FACTOR}\n")
    });
    format!(
        "GARAGE_RPC_SECRET={}\nGARAGE_ADMIN_TOKEN={}\n{replication}",
        secrets.garage_rpc_secret, secrets.garage_admin_token
    )
}

pub(crate) fn render_cluster_env(vip: &ClusterVip) -> String {
    format!(
        "CSFX_VIP_ADDRESS={}\nCSFX_VIP_PREFIX={}\nCSFX_VIP_ROUTER_ID={}\nTLS_SANS=localhost,127.0.0.1,{}\nCSFX_LOCAL_DNS_ADDRESSES={}\n",
        vip.address, vip.prefix_length, vip.router_id, vip.address, vip.address
    )
}

fn render_etcd_env(plan: &JoinPlan) -> String {
    format!(
        "ETCD_NAME={}\nETCD_INITIAL_CLUSTER={}\nETCD_INITIAL_CLUSTER_STATE=existing\n",
        plan.etcd_name, plan.etcd_initial_cluster
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secrets() -> ClusterSecrets {
        ClusterSecrets {
            jwt_secret: "jwt".into(),
            garage_admin_token: "admin".into(),
            object_storage_encryption_key: "enc".into(),
            db_password: "dbpw".into(),
            garage_rpc_secret: "rpc".into(),
            patroni_superuser_password: "super".into(),
            patroni_replication_password: "repl".into(),
            openbao_seal_key: "seal".into(),
            gateway_role_id: "role".into(),
            gateway_secret_id: "secret".into(),
            registry_role_id: "registry-role".into(),
            registry_secret_id: "registry-secret".into(),
            secret_key: Some("store".into()),
            site_secret: Some("site".into()),
            ceph_fsid: Some("fsid".into()),
            ceph_mon_secret: Some("mon".into()),
            ceph_admin_secret: Some("admin".into()),
        }
    }

    #[test]
    fn ceph_env_needs_every_cluster_secret() {
        assert_eq!(
            render_ceph_env(&secrets()).unwrap(),
            "CEPH_FSID=fsid\nCEPH_MON_SECRET=mon\nCEPH_ADMIN_SECRET=admin\n"
        );
        let partial = ClusterSecrets {
            ceph_admin_secret: None,
            ..secrets()
        };
        assert!(render_ceph_env(&partial).is_none());
    }

    fn plan() -> JoinPlan {
        JoinPlan {
            etcd_name: "node-b".into(),
            etcd_initial_cluster: "node-a=http://10.100.0.1:2380,node-b=http://10.100.0.2:2380"
                .into(),
            vip: None,
            join_secret_id: "secret".into(),
        }
    }

    #[test]
    fn cp_env_matches_setup_script_layout() {
        let env = render_cp_env(&secrets());
        assert!(env.contains("DATABASE_URL=postgres://csfx:dbpw@localhost:5432/csfx\n"));
        assert!(env.contains("JWT_SECRET=jwt\n"));
        assert!(env.contains("ETCD_ENDPOINTS=http://localhost:2379\n"));
        assert!(env.contains("OBJECT_STORAGE_ENCRYPTION_KEY=enc\n"));
        assert!(env.ends_with("CSFX_SECRET_KEY=store\nCSFX_SITE_SECRET=site\n"));
    }

    #[test]
    fn cp_env_omits_optional_secrets_the_cluster_does_not_have() {
        let mut older = secrets();
        older.site_secret = None;
        older.secret_key = None;
        let env = render_cp_env(&older);
        assert!(!env.contains("CSFX_SITE_SECRET"));
        assert!(!env.contains("CSFX_SECRET_KEY"));
    }

    #[test]
    fn etcd_env_joins_existing_cluster() {
        let env = render_etcd_env(&plan());
        assert!(env.contains("ETCD_NAME=node-b\n"));
        assert!(env.contains("ETCD_INITIAL_CLUSTER_STATE=existing\n"));
        assert!(env.contains(
            "ETCD_INITIAL_CLUSTER=node-a=http://10.100.0.1:2380,node-b=http://10.100.0.2:2380\n"
        ));
    }

    #[test]
    fn cluster_env_carries_vip_and_tls_names() {
        let vip = ClusterVip {
            address: "192.168.1.50".into(),
            prefix_length: 24,
            router_id: 51,
        };
        assert_eq!(
            render_cluster_env(&vip),
            "CSFX_VIP_ADDRESS=192.168.1.50\nCSFX_VIP_PREFIX=24\nCSFX_VIP_ROUTER_ID=51\nTLS_SANS=localhost,127.0.0.1,192.168.1.50\nCSFX_LOCAL_DNS_ADDRESSES=192.168.1.50\n"
        );
    }

    #[test]
    fn garage_env_requests_full_replication_behind_a_vip() {
        let vip = ClusterVip {
            address: "192.168.1.50".into(),
            prefix_length: 24,
            router_id: 51,
        };
        assert!(
            render_garage_env(&secrets(), Some(&vip)).ends_with("GARAGE_REPLICATION_FACTOR=3\n")
        );
    }

    #[test]
    fn garage_env_carries_rpc_secret() {
        assert_eq!(
            render_garage_env(&secrets(), None),
            "GARAGE_RPC_SECRET=rpc\nGARAGE_ADMIN_TOKEN=admin\n"
        );
    }

    fn temp_dir() -> std::path::PathBuf {
        std::env::temp_dir().join(format!("csfx-join-test-{}", uuid::Uuid::new_v4()))
    }

    #[test]
    fn files_are_written_with_the_requested_mode() {
        let dir = temp_dir();
        let path = dir.join("nested/secret.env");
        let path_str = path.to_str().unwrap();
        write_file(path_str, "first-longer-value", 0o600).unwrap();
        write_file(path_str, "short", 0o640).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "short");
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o640);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn clearing_a_directory_keeps_the_directory_itself() {
        let dir = temp_dir();
        std::fs::create_dir_all(dir.join("sub/deep")).unwrap();
        std::fs::write(dir.join("file"), b"x").unwrap();
        clear_directory(dir.to_str().unwrap()).unwrap();
        assert!(dir.exists());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        std::fs::remove_dir_all(&dir).unwrap();
        clear_directory(dir.to_str().unwrap()).unwrap();
    }

    #[test]
    fn node_certificate_replaces_the_previous_one_and_forces_a_reissue() {
        let dir = temp_dir();
        let dir_str = dir.to_str().unwrap();
        write_file(&format!("{dir_str}/server.crt.sans"), "stale", 0o600).unwrap();
        let certificate = NodeCertificate {
            chain_pem: "chain".into(),
            key_pem: "key".into(),
        };
        write_node_certificate(dir_str, &certificate).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("server.crt")).unwrap(),
            "chain"
        );
        let mode = std::fs::metadata(dir.join("server.key"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
        assert!(!dir.join("server.crt.sans").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn absent_vip_leaves_the_cluster_env_untouched() {
        apply_vip(None).unwrap();
    }

    #[tokio::test]
    async fn promotion_completes_once_the_gateway_accepts() {
        use axum::routing::post;
        crate::client::install_test_crypto_provider();
        let app = axum::Router::new().route(
            "/api/cluster/masters/promote",
            post(|| async { axum::http::StatusCode::OK }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let client = ApiClient::new(url, String::new(), None, None).unwrap();
        wait_for_promotion(&client).await.unwrap();
    }
}
