use anyhow::Result;
use sea_orm::DatabaseConnection;
use shared::leader::LeaderLease;
use std::collections::HashSet;
use std::os::unix::fs::OpenOptionsExt;
use std::sync::Arc;
use std::time::Duration;
use uuid::Uuid;

use super::planner::{self, MonChange, NodeView, OsdAdjustment};
use super::topology::{self, FailureDomain, ZONE_RULE};
use super::{helper, keys, store};
use crate::ceph::core::CephConfig;
use crate::ceph::ops::init_ceph_with;
use crate::db::volumes::DEFAULT_POOL;
use crate::services::volume::VolumeService;
use crate::{log_error, log_info, log_warn};

const INTERVAL: Duration = Duration::from_secs(30);
const MANAGER_CLIENT: &str = "csfx-volume-manager";
const MANAGER_KEYRING: &str = "csfx-volume-manager.keyring";
const MANAGED_PG_NUM: u32 = 32;
const MANAGED_REPLICATION: u32 = topology::COPIES as u32;

pub async fn run(db: DatabaseConnection, service: Arc<VolumeService>, leader: LeaderLease) {
    let mut tick = tokio::time::interval(INTERVAL);
    let mut attached_mons = Vec::new();
    loop {
        tick.tick().await;
        if leader.is_leader() {
            if let Err(e) = reconcile(&db).await {
                log_warn!(
                    "ceph_cluster",
                    &format!("Cluster pass incomplete err={e:#}")
                );
            }
        }
        if let Err(e) = attach_client(&db, &service, &mut attached_mons).await {
            log_warn!(
                "ceph_cluster",
                &format!("Ceph client not attached err={e:#}")
            );
        }
    }
}

async fn reconcile(db: &DatabaseConnection) -> Result<()> {
    let cluster = store::cluster(db).await?;
    let cap = shared::ceph_settings::osd_file_max_bytes(db).await?;
    let nodes = store::node_views(db).await?;
    if cluster.phase == store::PHASE_INACTIVE {
        return activate(db, &nodes, cap).await;
    }

    let status = helper::status().await?;
    if status.quorum_names.is_empty() {
        return Ok(());
    }
    adjust_mons(db, &nodes, &status.quorum_names).await?;
    forget_departed(&nodes).await?;
    for node in &nodes {
        if let Err(e) = maintain_osd(db, node, cap).await {
            log_error!(
                "ceph_cluster",
                &format!("OSD upkeep failed agent_id={} err={e:#}", node.agent_id)
            );
        }
    }
    if cluster.phase == store::PHASE_BOOTSTRAPPING
        && status.osdmap.num_up_osds as usize >= planner::MIN_OSD_NODES
    {
        store::set_phase(db, store::PHASE_ACTIVE, cluster.fsid).await?;
        log_info!("ceph_cluster", "Managed ceph cluster is active");
    }
    align_failure_domain(&nodes).await
}

async fn adjust_mons(db: &DatabaseConnection, nodes: &[NodeView], quorum: &[String]) -> Result<()> {
    match planner::mon_change(nodes, quorum) {
        None => {}
        Some(MonChange::Add(agent_id)) => {
            store::assign_mons(db, &[agent_id]).await?;
            log_info!(
                "ceph_cluster",
                &format!("Monitor assigned agent_id={agent_id}")
            );
        }
        Some(MonChange::Retire(agent_id)) => {
            store::retire_mon(db, agent_id).await?;
            log_info!(
                "ceph_cluster",
                &format!("Retiring monitor to balance zones agent_id={agent_id}")
            );
        }
    }
    Ok(())
}

async fn align_failure_domain(nodes: &[NodeView]) -> Result<()> {
    let rules = helper::pool_rules().await?;
    let spread_by_zone = rules.iter().any(|rule| rule == ZONE_RULE);
    if topology::failure_domain(nodes) == FailureDomain::Host {
        if spread_by_zone {
            helper::spread_pools_by(FailureDomain::Host).await?;
            log_warn!("ceph_cluster", "Too few zones, pools spread by host again");
        }
        return Ok(());
    }
    let tree = helper::osd_tree().await?;
    if !spread_by_zone && !tree.zones_fit_a_copy(nodes) {
        log_warn!(
            "ceph_cluster",
            "A zone is too small for a full copy, pools stay spread by host"
        );
        return Ok(());
    }
    for (host, zone) in tree.misplaced_hosts(nodes) {
        helper::place_host(&host, &zone).await?;
        log_info!(
            "ceph_cluster",
            &format!("Moved host into its zone host={host} zone={zone}")
        );
    }
    if rules.iter().any(|rule| rule != ZONE_RULE) {
        helper::spread_pools_by(FailureDomain::Zone).await?;
        log_info!("ceph_cluster", "Pools spread by zone");
    }
    Ok(())
}

async fn activate(db: &DatabaseConnection, nodes: &[NodeView], cap: Option<u64>) -> Result<()> {
    if !planner::should_activate(nodes, cap) {
        return Ok(());
    }
    let fsid = helper::fsid().await?;
    store::assign_mons(db, &planner::wanted_mons(nodes)).await?;
    store::set_phase(db, store::PHASE_BOOTSTRAPPING, Some(fsid.clone())).await?;
    log_info!(
        "ceph_cluster",
        &format!("Bootstrapping managed ceph cluster fsid={fsid}")
    );
    Ok(())
}

async fn forget_departed(nodes: &[NodeView]) -> Result<()> {
    let mons: HashSet<String> = nodes
        .iter()
        .filter(|node| node.mon)
        .map(|node| planner::mon_id(node.agent_id))
        .collect();
    for name in helper::mon_names().await? {
        if !mons.is_empty() && !mons.contains(&name) {
            helper::mon_remove(&name).await?;
            log_warn!(
                "ceph_cluster",
                &format!("Removed departed monitor mon={name}")
            );
        }
    }
    let osds: HashSet<u32> = nodes.iter().filter_map(|node| node.osd_id).collect();
    for id in helper::osd_ids().await? {
        if !osds.contains(&id) {
            helper::osd_purge(id).await?;
            log_warn!("ceph_cluster", &format!("Purged departed osd osd_id={id}"));
        }
    }
    Ok(())
}

async fn maintain_osd(db: &DatabaseConnection, node: &NodeView, cap: Option<u64>) -> Result<()> {
    let Some(osd_id) = node.osd_id else {
        return create_osd(db, node, cap).await;
    };
    match planner::osd_adjustment(node, cap) {
        None => Ok(()),
        Some(OsdAdjustment::Grow(bytes)) => {
            store::set_osd_file_bytes(db, node.agent_id, bytes).await?;
            helper::osd_reweight(osd_id, bytes).await?;
            log_info!(
                "ceph_cluster",
                &format!("Growing file osd osd_id={osd_id} bytes={bytes}")
            );
            Ok(())
        }
        Some(OsdAdjustment::MarkOut) => {
            helper::osd_out(osd_id).await?;
            store::set_osd_out(db, node.agent_id, true).await?;
            log_warn!(
                "ceph_cluster",
                &format!("Data partition is short of space, osd marked out osd_id={osd_id}")
            );
            Ok(())
        }
        Some(OsdAdjustment::MarkIn) => {
            helper::osd_in(osd_id).await?;
            store::set_osd_out(db, node.agent_id, false).await?;
            log_info!("ceph_cluster", &format!("OSD back in osd_id={osd_id}"));
            Ok(())
        }
        Some(OsdAdjustment::Drain) => drain(db, node, osd_id).await,
    }
}

async fn create_osd(db: &DatabaseConnection, node: &NodeView, cap: Option<u64>) -> Result<()> {
    let Some(backing) = planner::osd_backing(node, cap) else {
        return Ok(());
    };
    let uuid = Uuid::new_v4();
    let key = keys::generate_secret(chrono::Utc::now().timestamp() as u32);
    let id = helper::osd_new(uuid, &key).await?;
    store::assign_osd(db, node.agent_id, id, uuid, &key, &backing).await?;
    log_info!(
        "ceph_cluster",
        &format!("OSD assigned osd_id={id} agent_id={}", node.agent_id)
    );
    Ok(())
}

async fn drain(db: &DatabaseConnection, node: &NodeView, osd_id: u32) -> Result<()> {
    if !node.osd_out {
        helper::osd_out(osd_id).await?;
        store::set_osd_out(db, node.agent_id, true).await?;
        log_info!(
            "ceph_cluster",
            &format!("Draining osd to shrink it osd_id={osd_id}")
        );
        return Ok(());
    }
    if !helper::osd_safe_to_destroy(osd_id).await? {
        return Ok(());
    }
    helper::osd_purge(osd_id).await?;
    store::clear_osd(db, node.agent_id).await?;
    log_info!(
        "ceph_cluster",
        &format!("Drained osd removed osd_id={osd_id}")
    );
    Ok(())
}

async fn attach_client(
    db: &DatabaseConnection,
    service: &VolumeService,
    attached_mons: &mut Vec<String>,
) -> Result<()> {
    if store::cluster(db).await?.phase != store::PHASE_ACTIVE {
        return Ok(());
    }
    let ips = store::tunnel_ips(db).await?;
    let mut mon_hosts: Vec<String> = store::nodes(db)
        .await?
        .iter()
        .filter(|node| node.mon)
        .filter_map(|node| ips.get(&node.agent_id).cloned())
        .collect();
    mon_hosts.sort();
    if mon_hosts == *attached_mons {
        return Ok(());
    }
    let keyring_path = std::env::temp_dir().join(MANAGER_KEYRING);
    write_private(&keyring_path, &helper::manager_keyring().await?)?;
    let config = CephConfig {
        mon_hosts: mon_hosts.clone(),
        keyring_path: Some(keyring_path.to_string_lossy().into_owned()),
        client_name: MANAGER_CLIENT.to_string(),
        default_pool: DEFAULT_POOL.to_string(),
        default_pg_num: MANAGED_PG_NUM,
        default_replication: MANAGED_REPLICATION,
    };
    service.attach_ceph(Arc::new(init_ceph_with(config).await?));
    *attached_mons = mon_hosts;
    log_info!(
        "ceph_cluster",
        "Volume manager attached to the managed ceph cluster"
    );
    Ok(())
}

fn write_private(path: &std::path::Path, contents: &str) -> Result<()> {
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(contents.as_bytes())?;
    Ok(())
}
