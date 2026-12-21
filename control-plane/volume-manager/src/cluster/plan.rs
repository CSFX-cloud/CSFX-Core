use csfx_agent_api::ceph::{CephMon, CephNodePlan, OsdBacking, OsdPlan};
use entity::entities::{ceph_cluster, ceph_nodes};
use std::collections::HashMap;
use uuid::Uuid;

use super::planner::mon_id;
use super::store::PHASE_INACTIVE;

pub fn node_plan(
    cluster: &ceph_cluster::Model,
    nodes: &[ceph_nodes::Model],
    tunnel_ips: &HashMap<Uuid, String>,
    agent_id: Uuid,
) -> Option<CephNodePlan> {
    if cluster.phase == PHASE_INACTIVE {
        return None;
    }
    let node = nodes.iter().find(|node| node.agent_id == agent_id)?;
    let mut mons: Vec<CephMon> = nodes
        .iter()
        .filter(|node| node.mon)
        .filter_map(|node| {
            Some(CephMon {
                id: mon_id(node.agent_id),
                addr: tunnel_ips.get(&node.agent_id)?.clone(),
            })
        })
        .collect();
    mons.sort_by(|left, right| left.id.cmp(&right.id));
    Some(CephNodePlan {
        fsid: cluster.fsid.clone()?,
        public_addr: tunnel_ips.get(&agent_id)?.clone(),
        mons,
        mon_id: node.mon.then(|| mon_id(agent_id)),
        osd: osd_plan(node),
        admin: node.has_cluster_secrets,
    })
}

fn osd_plan(node: &ceph_nodes::Model) -> Option<OsdPlan> {
    let backing = match (&node.osd_device, node.osd_file_bytes) {
        (Some(path), _) => OsdBacking::Device { path: path.clone() },
        (None, Some(bytes)) => OsdBacking::File {
            size_bytes: bytes.max(0) as u64,
        },
        (None, None) => return None,
    };
    Some(OsdPlan {
        id: u32::try_from(node.osd_id?).ok()?,
        uuid: node.osd_uuid?.to_string(),
        key: node.osd_key.clone()?,
        backing,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cluster::store::PHASE_ACTIVE;

    fn cluster(phase: &str) -> ceph_cluster::Model {
        ceph_cluster::Model {
            id: true,
            phase: phase.to_string(),
            fsid: Some("fsid".to_string()),
            pool_ready: false,
            updated_at: None,
        }
    }

    fn node(agent_id: Uuid, mon: bool, osd_id: Option<i32>) -> ceph_nodes::Model {
        ceph_nodes::Model {
            agent_id,
            free_disks: serde_json::json!([]),
            data_free_bytes: 0,
            has_cluster_secrets: mon,
            reported_at: Default::default(),
            mon,
            osd_id,
            osd_uuid: osd_id.map(|_| Uuid::nil()),
            osd_key: osd_id.map(|_| "key".to_string()),
            osd_device: None,
            osd_file_bytes: osd_id.map(|_| 1024),
            osd_out: false,
            updated_at: None,
        }
    }

    #[test]
    fn nodes_learn_every_monitor_and_only_their_own_roles() {
        let (master, worker) = (Uuid::new_v4(), Uuid::new_v4());
        let nodes = [node(master, true, None), node(worker, false, Some(4))];
        let ips = HashMap::from([
            (master, "10.100.0.2".to_string()),
            (worker, "10.100.0.3".to_string()),
        ]);

        let plan = node_plan(&cluster(PHASE_ACTIVE), &nodes, &ips, worker).unwrap();
        assert_eq!(plan.public_addr, "10.100.0.3");
        assert_eq!(plan.mon_host(), "10.100.0.2");
        assert_eq!(plan.mon_id, None);
        assert!(!plan.admin);
        let osd = plan.osd.unwrap();
        assert_eq!(osd.id, 4);
        assert_eq!(osd.backing, OsdBacking::File { size_bytes: 1024 });

        let master_plan = node_plan(&cluster(PHASE_ACTIVE), &nodes, &ips, master).unwrap();
        assert_eq!(master_plan.mon_id, Some(mon_id(master)));
        assert!(master_plan.admin);
        assert!(master_plan.osd.is_none());
    }

    #[test]
    fn inactive_clusters_and_unknown_nodes_have_no_plan() {
        let agent = Uuid::new_v4();
        let nodes = [node(agent, true, None)];
        let ips = HashMap::from([(agent, "10.100.0.2".to_string())]);
        assert!(node_plan(&cluster(PHASE_INACTIVE), &nodes, &ips, agent).is_none());
        assert!(node_plan(&cluster(PHASE_ACTIVE), &nodes, &ips, Uuid::new_v4()).is_none());
        assert!(node_plan(&cluster(PHASE_ACTIVE), &nodes, &HashMap::new(), agent).is_none());
    }
}
