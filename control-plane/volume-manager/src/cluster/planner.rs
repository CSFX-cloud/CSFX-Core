use csfx_agent_api::ceph::{FreeDisk, OsdBacking};
use std::collections::HashMap;
use uuid::Uuid;

pub const MIN_OSD_NODES: usize = 3;
pub const MIN_MONS: usize = 3;
const ZONE_SAFE_MONS: [(usize, usize); 2] = [(5, 2), (3, 1)];
pub const GIB: u64 = 1 << 30;
pub const MIN_FILE_OSD_BYTES: u64 = 10 * GIB;
pub const MIN_DISK_BYTES: u64 = 10 * GIB;
pub const DATA_RESERVE_BYTES: u64 = 10 * GIB;

#[derive(Debug, Clone)]
pub struct NodeView {
    pub agent_id: Uuid,
    pub zone: String,
    pub master: bool,
    pub online: bool,
    pub fresh: bool,
    pub tunnel_ip: Option<String>,
    pub free_disks: Vec<FreeDisk>,
    pub data_free_bytes: u64,
    pub has_cluster_secrets: bool,
    pub mon: bool,
    pub osd_id: Option<u32>,
    pub osd_file_bytes: Option<u64>,
    pub osd_out: bool,
}

impl NodeView {
    fn reachable(&self) -> bool {
        self.online && self.fresh && self.tunnel_ip.is_some()
    }

    pub fn mon_candidate(&self) -> bool {
        self.master && self.has_cluster_secrets && self.reachable()
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum OsdAdjustment {
    Grow(u64),
    Drain,
    MarkOut,
    MarkIn,
}

#[derive(Debug, PartialEq, Eq)]
pub enum MonChange {
    Add(Uuid),
    Retire(Uuid),
}

pub fn mon_id(agent_id: Uuid) -> String {
    format!("m{}", &agent_id.simple().to_string()[..8])
}

pub fn file_osd_bytes(data_free_bytes: u64, cap: Option<u64>) -> u64 {
    let half = data_free_bytes / 2;
    cap.map_or(half, |cap| cap.min(half))
}

pub fn osd_backing(node: &NodeView, cap: Option<u64>) -> Option<OsdBacking> {
    if !node.reachable() {
        return None;
    }
    let disk = node
        .free_disks
        .iter()
        .filter(|disk| disk.size_bytes >= MIN_DISK_BYTES)
        .max_by_key(|disk| disk.size_bytes);
    if let Some(disk) = disk {
        return Some(OsdBacking::Device {
            path: disk.path.clone(),
        });
    }
    let size_bytes = file_osd_bytes(node.data_free_bytes, cap);
    (size_bytes >= MIN_FILE_OSD_BYTES).then_some(OsdBacking::File { size_bytes })
}

pub fn should_activate(nodes: &[NodeView], cap: Option<u64>) -> bool {
    let capable = nodes
        .iter()
        .filter(|node| node.osd_id.is_some() || osd_backing(node, cap).is_some())
        .count();
    capable >= MIN_OSD_NODES && nodes.iter().any(NodeView::mon_candidate)
}

pub fn wanted_mons(nodes: &[NodeView]) -> Vec<Uuid> {
    let mut candidates: Vec<&NodeView> = nodes
        .iter()
        .filter(|node| node.mon || node.mon_candidate())
        .collect();
    candidates.sort_by_key(|node| (!node.mon, node.agent_id));
    ZONE_SAFE_MONS
        .into_iter()
        .find_map(|(count, per_zone)| zone_safe_mons(&candidates, count, per_zone))
        .unwrap_or_else(|| {
            let current = candidates.iter().filter(|node| node.mon).count();
            candidates
                .iter()
                .take(current.max(MIN_MONS))
                .map(|node| node.agent_id)
                .collect()
        })
}

fn zone_safe_mons(candidates: &[&NodeView], count: usize, per_zone: usize) -> Option<Vec<Uuid>> {
    let mut used: HashMap<&str, usize> = HashMap::new();
    let picked: Vec<Uuid> = candidates
        .iter()
        .filter(|node| {
            let in_zone = used.entry(&node.zone).or_default();
            *in_zone += 1;
            *in_zone <= per_zone
        })
        .take(count)
        .map(|node| node.agent_id)
        .collect();
    (picked.len() == count).then_some(picked)
}

pub fn mon_change(nodes: &[NodeView], quorum: &[String]) -> Option<MonChange> {
    let current: Vec<Uuid> = nodes
        .iter()
        .filter(|node| node.mon)
        .map(|node| node.agent_id)
        .collect();
    if !current.iter().all(|id| quorum.contains(&mon_id(*id))) {
        return None;
    }
    let wanted = wanted_mons(nodes);
    let missing = wanted.iter().find(|id| !current.contains(id));
    let surplus = current.iter().find(|id| !wanted.contains(id));
    missing
        .map(|id| MonChange::Add(*id))
        .or_else(|| surplus.map(|id| MonChange::Retire(*id)))
}

pub fn osd_adjustment(node: &NodeView, cap: Option<u64>) -> Option<OsdAdjustment> {
    let (Some(_), Some(current)) = (node.osd_id, node.osd_file_bytes) else {
        return None;
    };
    if cap.is_some_and(|cap| cap < current) {
        return Some(OsdAdjustment::Drain);
    }
    if !node.osd_out && node.data_free_bytes < DATA_RESERVE_BYTES {
        return Some(OsdAdjustment::MarkOut);
    }
    if node.osd_out && node.data_free_bytes >= 2 * DATA_RESERVE_BYTES {
        return Some(OsdAdjustment::MarkIn);
    }
    let wanted = cap?;
    let headroom = node.data_free_bytes.saturating_sub(DATA_RESERVE_BYTES);
    (wanted > current && wanted - current <= headroom).then_some(OsdAdjustment::Grow(wanted))
}

#[cfg(test)]
pub(super) mod test_nodes {
    use super::*;

    pub fn node_in(zone: &str, master: bool) -> NodeView {
        NodeView {
            agent_id: Uuid::new_v4(),
            zone: zone.to_string(),
            master,
            online: true,
            fresh: true,
            tunnel_ip: Some("10.100.0.2".to_string()),
            free_disks: Vec::new(),
            data_free_bytes: 100 * GIB,
            has_cluster_secrets: master,
            mon: false,
            osd_id: None,
            osd_file_bytes: None,
            osd_out: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::test_nodes::node_in;
    use super::*;

    fn node(master: bool, data_free_gib: u64) -> NodeView {
        NodeView {
            data_free_bytes: data_free_gib * GIB,
            ..node_in("default", master)
        }
    }

    fn quorum(nodes: &[NodeView]) -> Vec<String> {
        nodes
            .iter()
            .filter(|node| node.mon)
            .map(|node| mon_id(node.agent_id))
            .collect()
    }

    fn settle(nodes: &mut [NodeView]) -> Vec<usize> {
        let mut sizes = Vec::new();
        while let Some(change) = mon_change(nodes, &quorum(nodes)) {
            let (id, mon) = match change {
                MonChange::Add(id) => (id, true),
                MonChange::Retire(id) => (id, false),
            };
            let node = nodes.iter_mut().find(|node| node.agent_id == id).unwrap();
            node.mon = mon;
            sizes.push(quorum(nodes).len());
            assert!(sizes.len() < 10, "monitor layout never settles");
        }
        sizes
    }

    fn mons_in(nodes: &[NodeView], zone: &str) -> usize {
        nodes
            .iter()
            .filter(|node| node.mon && node.zone == zone)
            .count()
    }

    #[test]
    fn free_disks_are_preferred_over_image_files() {
        let mut with_disk = node(false, 100);
        with_disk.free_disks = vec![
            FreeDisk {
                path: "/dev/vdc".to_string(),
                size_bytes: 20 * GIB,
            },
            FreeDisk {
                path: "/dev/vdd".to_string(),
                size_bytes: 50 * GIB,
            },
            FreeDisk {
                path: "/dev/vde".to_string(),
                size_bytes: GIB,
            },
        ];
        assert_eq!(
            osd_backing(&with_disk, None),
            Some(OsdBacking::Device {
                path: "/dev/vdd".to_string()
            })
        );
        assert_eq!(
            osd_backing(&node(false, 100), None),
            Some(OsdBacking::File {
                size_bytes: 50 * GIB
            })
        );
        assert_eq!(
            osd_backing(&node(false, 100), Some(30 * GIB)),
            Some(OsdBacking::File {
                size_bytes: 30 * GIB
            })
        );
        assert_eq!(osd_backing(&node(false, 15), None), None);
    }

    #[test]
    fn unreachable_nodes_get_no_osd() {
        let mut offline = node(false, 100);
        offline.online = false;
        let mut stale = node(false, 100);
        stale.fresh = false;
        let mut addressless = node(false, 100);
        addressless.tunnel_ip = None;
        for unreachable in [offline, stale, addressless] {
            assert_eq!(osd_backing(&unreachable, None), None);
        }
    }

    #[test]
    fn activation_needs_three_capable_nodes_and_a_master_with_secrets() {
        let workers = vec![node(false, 100), node(false, 100), node(false, 100)];
        assert!(!should_activate(&workers, None));
        let mut cluster = workers.clone();
        cluster[0] = node(true, 100);
        assert!(should_activate(&cluster, None));
        assert!(!should_activate(&cluster[..2], None));
    }

    #[test]
    fn a_single_zone_keeps_three_mons_on_masters_with_secrets() {
        let mut nodes = vec![
            node(true, 100),
            node(true, 100),
            node(false, 100),
            node(true, 100),
            node(true, 100),
        ];
        nodes[0].mon = true;
        let wanted = wanted_mons(&nodes);
        assert_eq!(wanted.len(), 3);
        assert!(wanted.contains(&nodes[0].agent_id));
        assert!(!wanted.contains(&nodes[2].agent_id));
        assert_eq!(settle(&mut nodes), [2, 3]);
        for node in nodes.iter_mut().filter(|node| !node.mon) {
            node.has_cluster_secrets = false;
        }
        nodes[0].zone = "b".to_string();
        assert_eq!(mon_change(&nodes, &quorum(&nodes)), None);
    }

    #[test]
    fn mons_leave_a_shared_zone_one_at_a_time() {
        let mut nodes: Vec<NodeView> = ["a", "a", "a", "b", "b", "b", "c", "c", "c"]
            .into_iter()
            .map(|zone| node_in(zone, true))
            .collect();
        for node in &mut nodes[..3] {
            node.mon = true;
        }
        assert_eq!(settle(&mut nodes), [4, 5, 6, 5]);
        for zone in ["a", "b", "c"] {
            assert!((1..=2).contains(&mons_in(&nodes, zone)), "{zone}");
        }
    }

    #[test]
    fn mon_counts_stay_odd_when_zones_lack_masters() {
        let mut nodes: Vec<NodeView> = ["a", "a", "b", "c"]
            .into_iter()
            .map(|zone| node_in(zone, true))
            .collect();
        settle(&mut nodes);
        for zone in ["a", "b", "c"] {
            assert_eq!(mons_in(&nodes, zone), 1, "{zone}");
        }
    }

    #[test]
    fn a_lost_zone_leaves_the_monitors_alone() {
        let mut nodes: Vec<NodeView> = ["a", "a", "b", "b", "c", "c"]
            .into_iter()
            .map(|zone| node_in(zone, true))
            .collect();
        settle(&mut nodes);
        let alive: Vec<NodeView> = nodes
            .iter()
            .filter(|node| node.zone != "a")
            .cloned()
            .collect();
        for node in nodes.iter_mut().filter(|node| node.zone == "a") {
            node.online = false;
        }
        assert!(quorum(&alive).len() > quorum(&nodes).len() / 2);
        assert_eq!(mon_change(&nodes, &quorum(&alive)), None);
    }

    #[test]
    fn file_osds_grow_shrink_and_step_out_when_the_data_partition_fills() {
        let mut osd = node(false, 100);
        osd.osd_id = Some(3);
        osd.osd_file_bytes = Some(40 * GIB);
        assert_eq!(osd_adjustment(&osd, None), None);
        assert_eq!(
            osd_adjustment(&osd, Some(60 * GIB)),
            Some(OsdAdjustment::Grow(60 * GIB))
        );
        assert_eq!(osd_adjustment(&osd, Some(200 * GIB)), None);
        assert_eq!(
            osd_adjustment(&osd, Some(20 * GIB)),
            Some(OsdAdjustment::Drain)
        );

        osd.data_free_bytes = 5 * GIB;
        assert_eq!(osd_adjustment(&osd, None), Some(OsdAdjustment::MarkOut));
        osd.osd_out = true;
        assert_eq!(osd_adjustment(&osd, None), None);
        osd.data_free_bytes = 25 * GIB;
        assert_eq!(osd_adjustment(&osd, None), Some(OsdAdjustment::MarkIn));
    }

    #[test]
    fn device_osds_are_never_adjusted() {
        let mut osd = node(false, 1);
        osd.osd_id = Some(1);
        assert_eq!(osd_adjustment(&osd, Some(GIB)), None);
    }

    #[test]
    fn mon_ids_are_short_and_stable() {
        let agent = Uuid::parse_str("0123456789abcdef0123456789abcdef").unwrap();
        assert_eq!(mon_id(agent), "m01234567");
    }
}
