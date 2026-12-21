use csfx_agent_api::ceph::{FreeDisk, OsdBacking};
use uuid::Uuid;

pub const MIN_OSD_NODES: usize = 3;
pub const MAX_MONS: usize = 3;
pub const GIB: u64 = 1 << 30;
pub const MIN_FILE_OSD_BYTES: u64 = 10 * GIB;
pub const MIN_DISK_BYTES: u64 = 10 * GIB;
pub const DATA_RESERVE_BYTES: u64 = 10 * GIB;

#[derive(Debug, Clone)]
pub struct NodeView {
    pub agent_id: Uuid,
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

pub fn mons_to_add(nodes: &[NodeView]) -> Vec<Uuid> {
    let current = nodes.iter().filter(|node| node.mon).count();
    let mut candidates: Vec<&NodeView> = nodes
        .iter()
        .filter(|node| !node.mon && node.mon_candidate())
        .collect();
    candidates.sort_by_key(|node| node.agent_id);
    candidates
        .into_iter()
        .take(MAX_MONS.saturating_sub(current))
        .map(|node| node.agent_id)
        .collect()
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
mod tests {
    use super::*;

    fn node(master: bool, data_free_gib: u64) -> NodeView {
        NodeView {
            agent_id: Uuid::new_v4(),
            master,
            online: true,
            fresh: true,
            tunnel_ip: Some("10.100.0.2".to_string()),
            free_disks: Vec::new(),
            data_free_bytes: data_free_gib * GIB,
            has_cluster_secrets: master,
            mon: false,
            osd_id: None,
            osd_file_bytes: None,
            osd_out: false,
        }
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
    fn mons_fill_up_to_three_on_masters_with_secrets() {
        let mut nodes = vec![
            node(true, 100),
            node(true, 100),
            node(false, 100),
            node(true, 100),
            node(true, 100),
        ];
        nodes[0].mon = true;
        let added = mons_to_add(&nodes);
        assert_eq!(added.len(), 2);
        assert!(!added.contains(&nodes[0].agent_id));
        assert!(!added.contains(&nodes[2].agent_id));
        nodes[1].has_cluster_secrets = false;
        nodes[3].has_cluster_secrets = false;
        nodes[4].has_cluster_secrets = false;
        assert!(mons_to_add(&nodes).is_empty());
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
