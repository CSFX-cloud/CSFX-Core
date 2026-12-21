use anyhow::{Context, Result};
use csfx_agent_api::ceph::CephNodePlan;
use std::path::Path;
use tracing::{info, warn};

use super::conf::{ceph, cluster_reachable, give_to_ceph, mon_keyring, read_secrets};
use crate::cmd;
use crate::master_join::{systemctl, write_file};

const MON_ROOT: &str = "/var/lib/ceph/mon";
const MGR_ROOT: &str = "/var/lib/ceph/mgr";
const STAGING: &str = "/run/csfx-ceph";
const DONE_MARKER: &str = "done";
const ALREADY_IN_MONMAP: &str = "already exists";

fn mon_dir(id: &str) -> String {
    format!("{MON_ROOT}/ceph-{id}")
}

fn mgr_dir(id: &str) -> String {
    format!("{MGR_ROOT}/ceph-{id}")
}

fn mon_unit(id: &str) -> String {
    format!("csfx-ceph-mon@{id}.service")
}

fn mgr_unit(id: &str) -> String {
    format!("csfx-ceph-mgr@{id}.service")
}

pub fn monitor_address(addr: &str) -> String {
    format!("[v2:{addr}:3300,v1:{addr}:6789]")
}

pub async fn ensure_mon(plan: &CephNodePlan, id: &str) -> Result<()> {
    let dir = mon_dir(id);
    if !Path::new(&dir).join(DONE_MARKER).exists() {
        create_mon(plan, id, &dir).await?;
    }
    systemctl("start", &mon_unit(id)).await
}

async fn create_mon(plan: &CephNodePlan, id: &str, dir: &str) -> Result<()> {
    let keyring = format!("{STAGING}/mon.keyring");
    let monmap = format!("{STAGING}/monmap");
    write_file(&keyring, &mon_keyring(&read_secrets()?), 0o600)?;
    if cluster_reachable().await {
        join_monmap(plan, id, &monmap).await?;
    } else {
        initial_monmap(plan, &monmap).await?;
    }
    if Path::new(dir).exists() {
        std::fs::remove_dir_all(dir).with_context(|| format!("Failed to clear {dir}"))?;
    }
    std::fs::create_dir_all(dir).with_context(|| format!("Failed to create {dir}"))?;
    give_to_ceph(dir).await?;
    give_to_ceph(STAGING).await?;
    cmd::run_ok(
        "ceph-mon",
        &[
            "--mkfs",
            "-i",
            id,
            "--monmap",
            &monmap,
            "--keyring",
            &keyring,
            "--setuser",
            "ceph",
            "--setgroup",
            "ceph",
        ],
        &[],
    )
    .await?;
    std::fs::remove_dir_all(STAGING).with_context(|| format!("Failed to clear {STAGING}"))?;
    write_file(&format!("{dir}/{DONE_MARKER}"), "", 0o644)?;
    give_to_ceph(dir).await?;
    info!(mon = %id, "Ceph monitor created");
    Ok(())
}

async fn initial_monmap(plan: &CephNodePlan, path: &str) -> Result<()> {
    let mut args = vec![
        "--create".to_string(),
        "--clobber".to_string(),
        "--fsid".to_string(),
        plan.fsid.clone(),
    ];
    for mon in &plan.mons {
        args.extend([
            "--addv".to_string(),
            mon.id.clone(),
            monitor_address(&mon.addr),
        ]);
    }
    args.push(path.to_string());
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    cmd::run_ok("monmaptool", &args, &[]).await
}

async fn join_monmap(plan: &CephNodePlan, id: &str, path: &str) -> Result<()> {
    let address = monitor_address(&plan.public_addr);
    if let Err(e) = ceph(&["mon", "add", id, &address]).await {
        if !format!("{e:#}").contains(ALREADY_IN_MONMAP) {
            return Err(e);
        }
    }
    ceph(&["mon", "getmap", "-o", path]).await.map(drop)
}

pub async fn ensure_mgr(id: &str) -> Result<()> {
    let dir = mgr_dir(id);
    let keyring = format!("{dir}/keyring");
    if !Path::new(&keyring).exists() {
        let entity = format!("mgr.{id}");
        let key = ceph(&[
            "auth",
            "get-or-create",
            &entity,
            "mon",
            "allow profile mgr",
            "osd",
            "allow *",
            "mds",
            "allow *",
        ])
        .await?;
        write_file(&keyring, &key, 0o600)?;
        give_to_ceph(&dir).await?;
    }
    systemctl("start", &mgr_unit(id)).await
}

pub async fn remove_stale(plan: &CephNodePlan) {
    for id in local_ids(MON_ROOT) {
        let known = plan.mons.iter().any(|mon| mon.id == id);
        if !known && plan.mon_id.as_deref() != Some(id.as_str()) {
            retire(&mon_unit(&id), &mon_dir(&id)).await;
        }
    }
    for id in local_ids(MGR_ROOT) {
        if plan.mon_id.as_deref() != Some(id.as_str()) {
            retire(&mgr_unit(&id), &mgr_dir(&id)).await;
        }
    }
}

async fn retire(unit: &str, dir: &str) {
    if let Err(e) = systemctl("stop", unit).await {
        warn!(unit, error = %e, "Failed to stop retired ceph daemon");
        return;
    }
    match std::fs::remove_dir_all(dir) {
        Ok(()) => info!(unit, "Retired ceph daemon removed"),
        Err(e) => warn!(dir, error = %e, "Failed to remove retired ceph daemon data"),
    }
}

pub fn local_ids(root: &str) -> Vec<String> {
    std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            Some(name.strip_prefix("ceph-")?.to_string())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monitors_listen_on_both_messenger_versions() {
        assert_eq!(
            monitor_address("10.100.0.2"),
            "[v2:10.100.0.2:3300,v1:10.100.0.2:6789]"
        );
    }

    #[test]
    fn local_daemon_ids_come_from_their_data_directories() {
        let root = std::env::temp_dir().join(format!("csfx-ceph-ids-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("ceph-ma")).unwrap();
        std::fs::create_dir_all(root.join("other")).unwrap();
        assert_eq!(local_ids(&root.to_string_lossy()), vec!["ma".to_string()]);
        std::fs::remove_dir_all(root).unwrap();
    }
}
