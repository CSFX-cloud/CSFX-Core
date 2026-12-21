use anyhow::{Context, Result};
use csfx_agent_api::ceph::CephNodePlan;

use crate::cmd;
use crate::master_join::write_file;

pub const CONF_PATH: &str = "/etc/ceph/ceph.conf";
pub const ADMIN_KEYRING: &str = "/etc/ceph/ceph.client.admin.keyring";
const CEPH_ENV: &str = "/etc/csfx/ceph.env";
const CEPH_OWNER: &str = "ceph:ceph";
const CONNECT_TIMEOUT_SECS: &str = "10";
const OSD_MEMORY_TARGET_BYTES: u64 = 1 << 30;

pub struct CephSecrets {
    pub mon: String,
    pub admin: String,
}

pub fn read_secrets() -> Result<CephSecrets> {
    let env = std::fs::read_to_string(CEPH_ENV)
        .with_context(|| format!("{CEPH_ENV} is missing, this node cannot run monitors"))?;
    parse_secrets(&env)
}

fn parse_secrets(env: &str) -> Result<CephSecrets> {
    let value = |key: &str| {
        env.lines()
            .find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
            .map(|value| value.trim().to_string())
            .with_context(|| format!("{key} is missing from {CEPH_ENV}"))
    };
    Ok(CephSecrets {
        mon: value("CEPH_MON_SECRET")?,
        admin: value("CEPH_ADMIN_SECRET")?,
    })
}

pub fn render_conf(plan: &CephNodePlan) -> String {
    format!(
        "[global]\n\
         fsid = {}\n\
         mon_host = {}\n\
         public_addr = {}\n\
         auth_cluster_required = cephx\n\
         auth_service_required = cephx\n\
         auth_client_required = cephx\n\
         auth_allow_insecure_global_id_reclaim = false\n\
         osd_pool_default_size = 3\n\
         osd_pool_default_min_size = 2\n\
         osd_memory_target = {OSD_MEMORY_TARGET_BYTES}\n\
         mon_allow_pool_delete = false\n\
         log_to_file = false\n\
         log_to_stderr = true\n\
         mon_cluster_log_to_file = false\n",
        plan.fsid,
        plan.mon_host(),
        plan.public_addr
    )
}

pub fn admin_keyring(secret: &str) -> String {
    format!(
        "[client.admin]\n\tkey = {secret}\n\tcaps mds = \"allow *\"\n\tcaps mgr = \"allow *\"\n\tcaps mon = \"allow *\"\n\tcaps osd = \"allow *\"\n"
    )
}

pub fn mon_keyring(secrets: &CephSecrets) -> String {
    format!(
        "[mon.]\n\tkey = {}\n\tcaps mon = \"allow *\"\n{}",
        secrets.mon,
        admin_keyring(&secrets.admin)
    )
}

pub fn write_conf(plan: &CephNodePlan) -> Result<()> {
    write_file(CONF_PATH, &render_conf(plan), 0o644)?;
    if plan.admin {
        write_file(ADMIN_KEYRING, &admin_keyring(&read_secrets()?.admin), 0o600)?;
    }
    Ok(())
}

pub async fn give_to_ceph(path: &str) -> Result<()> {
    cmd::run_ok("chown", &["-R", CEPH_OWNER, path], &[]).await
}

pub async fn ceph(args: &[&str]) -> Result<String> {
    let mut full = vec!["--connect-timeout", CONNECT_TIMEOUT_SECS];
    full.extend_from_slice(args);
    cmd::stdout("ceph", &full).await
}

pub async fn cluster_reachable() -> bool {
    ceph(&["status", "--format", "json"]).await.is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use csfx_agent_api::ceph::CephMon;

    #[test]
    fn secrets_are_read_from_the_env_file() {
        let secrets =
            parse_secrets("CEPH_FSID=f\nCEPH_MON_SECRET=AQm==\nCEPH_ADMIN_SECRET=AQa==\n").unwrap();
        assert_eq!(secrets.mon, "AQm==");
        assert_eq!(secrets.admin, "AQa==");
        assert!(parse_secrets("CEPH_FSID=f\n").is_err());
    }

    #[test]
    fn conf_binds_daemons_to_the_tunnel_address() {
        let plan = CephNodePlan {
            fsid: "fsid".to_string(),
            public_addr: "10.100.0.4".to_string(),
            mons: vec![CephMon {
                id: "ma".to_string(),
                addr: "10.100.0.2".to_string(),
            }],
            mon_id: None,
            osd: None,
            admin: false,
        };
        let conf = render_conf(&plan);
        assert!(conf.contains("fsid = fsid\n"));
        assert!(conf.contains("mon_host = 10.100.0.2\n"));
        assert!(conf.contains("public_addr = 10.100.0.4\n"));
    }

    #[test]
    fn mon_keyrings_carry_the_admin_client() {
        let keyring = mon_keyring(&CephSecrets {
            mon: "M".to_string(),
            admin: "A".to_string(),
        });
        assert!(keyring.starts_with("[mon.]\n\tkey = M\n"));
        assert!(keyring.contains("[client.admin]\n\tkey = A\n"));
    }
}
