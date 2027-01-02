use serde::Deserialize;
use std::collections::{BTreeMap, HashSet};

use super::planner::NodeView;

pub const COPIES: usize = 3;
pub const ZONE_RULE: &str = "csfx-zone";
const MAX_FILL_PERCENT: u64 = 75;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureDomain {
    Host,
    Zone,
}

#[derive(Debug, Deserialize)]
pub struct OsdTree {
    nodes: Vec<TreeNode>,
    summary: Usage,
}

#[derive(Debug, Deserialize)]
struct TreeNode {
    id: i64,
    name: String,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    kb: u64,
    #[serde(default)]
    children: Vec<i64>,
}

#[derive(Debug, Deserialize)]
struct Usage {
    total_kb_used: u64,
}

pub fn bucket_name(zone: &str) -> String {
    format!("{ZONE_RULE}-{zone}")
}

pub fn failure_domain(nodes: &[NodeView]) -> FailureDomain {
    let zones: HashSet<&str> = nodes
        .iter()
        .filter(|node| node.osd_id.is_some() && !node.osd_out)
        .map(|node| node.zone.as_str())
        .collect();
    if zones.len() >= COPIES {
        FailureDomain::Zone
    } else {
        FailureDomain::Host
    }
}

impl OsdTree {
    pub fn zones_fit_a_copy(&self, nodes: &[NodeView]) -> bool {
        let mut capacity: BTreeMap<&str, u64> = BTreeMap::new();
        for node in nodes.iter().filter(|node| !node.osd_out) {
            if let Some(id) = node.osd_id {
                *capacity.entry(&node.zone).or_default() += self.osd_kb(id);
            }
        }
        let copy_kb = self.summary.total_kb_used / COPIES as u64;
        capacity
            .values()
            .all(|kb| *kb > 0 && copy_kb <= kb / 100 * MAX_FILL_PERCENT)
    }

    pub fn misplaced_hosts(&self, nodes: &[NodeView]) -> BTreeMap<String, String> {
        nodes
            .iter()
            .filter_map(|node| {
                let host = self.parent(i64::from(node.osd_id?), "host")?;
                let placed = self
                    .parent(host.id, "zone")
                    .is_some_and(|zone| zone.name == bucket_name(&node.zone));
                (!placed).then(|| (host.name.clone(), node.zone.clone()))
            })
            .collect()
    }

    fn osd_kb(&self, id: u32) -> u64 {
        self.nodes
            .iter()
            .find(|node| node.id == i64::from(id))
            .map_or(0, |node| node.kb)
    }

    fn parent(&self, id: i64, kind: &str) -> Option<&TreeNode> {
        self.nodes
            .iter()
            .find(|node| node.kind == kind && node.children.contains(&id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cluster::planner::test_nodes::node_in;

    const TREE: &str = r#"{"nodes": [
        {"id": -1, "name": "default", "type": "root", "kb": 400, "children": [-9, -4, -6, -8]},
        {"id": -9, "name": "csfx-zone-a", "type": "zone", "kb": 100, "children": [-2]},
        {"id": -2, "name": "h0", "type": "host", "kb": 1000, "children": [0]},
        {"id": 0, "name": "osd.0", "type": "osd", "kb": 1000},
        {"id": -4, "name": "h1", "type": "host", "kb": 1000, "children": [1]},
        {"id": 1, "name": "osd.1", "type": "osd", "kb": 1000},
        {"id": -6, "name": "h2", "type": "host", "kb": 1000, "children": [2]},
        {"id": 2, "name": "osd.2", "type": "osd", "kb": 1000},
        {"id": -8, "name": "h3", "type": "host", "kb": 0, "children": [3]},
        {"id": 3, "name": "osd.3", "type": "osd", "kb": 0}
    ], "stray": [], "summary": {"total_kb_used": USED}}"#;

    fn tree(used_kb: u64) -> OsdTree {
        serde_json::from_str(&TREE.replace("USED", &used_kb.to_string())).unwrap()
    }

    fn osd(zone: &str, id: u32) -> NodeView {
        NodeView {
            osd_id: Some(id),
            ..node_in(zone, false)
        }
    }

    #[test]
    fn zones_become_the_failure_domain_once_every_copy_has_its_own() {
        let mut nodes = vec![osd("a", 0), osd("a", 1), osd("b", 2), node_in("c", false)];
        assert_eq!(failure_domain(&nodes), FailureDomain::Host);
        nodes[3].osd_id = Some(3);
        assert_eq!(failure_domain(&nodes), FailureDomain::Zone);
        nodes[3].osd_out = true;
        assert_eq!(failure_domain(&nodes), FailureDomain::Host);
    }

    #[test]
    fn only_hosts_outside_their_zone_are_moved() {
        let nodes = [osd("a", 0), osd("b", 1), osd("c", 2), osd("c", 9)];
        let moves = tree(0).misplaced_hosts(&nodes);
        assert_eq!(
            moves.into_iter().collect::<Vec<_>>(),
            [
                ("h1".to_string(), "b".to_string()),
                ("h2".to_string(), "c".to_string())
            ]
        );
    }

    #[test]
    fn a_zone_that_cannot_hold_a_copy_blocks_the_switch() {
        let nodes = [osd("a", 0), osd("b", 1), osd("c", 2)];
        assert!(tree(2250).zones_fit_a_copy(&nodes));
        assert!(!tree(2400).zones_fit_a_copy(&nodes));
        let unreported = [osd("a", 0), osd("b", 1), osd("c", 3)];
        assert!(!tree(0).zones_fit_a_copy(&unreported));
    }
}
