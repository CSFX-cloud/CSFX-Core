use std::collections::HashMap;
use uuid::Uuid;

use super::spec::{ClusterSpec, NodeSize};
use crate::managed_services::Progress;

pub const SERVER_POOL: &str = "server";
const RUNNING: &str = "running";
const FAILED: &str = "failed";

#[derive(Debug, Clone, PartialEq)]
pub struct DesiredNode {
    pub name: String,
    pub pool: String,
    pub index: u8,
    pub size: NodeSize,
}

impl DesiredNode {
    pub fn is_server(&self) -> bool {
        self.pool == SERVER_POOL
    }

    pub fn is_first_server(&self) -> bool {
        self.is_server() && self.index == 0
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ObservedNode {
    pub id: Uuid,
    pub name: String,
    pub status: String,
}

#[derive(Debug, PartialEq)]
pub struct Plan {
    pub create: Vec<DesiredNode>,
    pub remove: Vec<ObservedNode>,
    pub ready: usize,
    pub failed: usize,
    pub desired: usize,
}

impl Plan {
    pub fn progress(&self) -> Progress {
        Progress {
            ready: self.ready,
            desired: self.desired,
            failed: self.failed,
            surplus: self.remove.len(),
        }
    }
}

pub fn node_name(cluster: &str, pool: &str, index: u8) -> String {
    format!("{cluster}-{pool}-{index}")
}

pub fn desired_nodes(cluster: &str, spec: &ClusterSpec) -> Vec<DesiredNode> {
    let pools = std::iter::once((SERVER_POOL, spec.control_plane, spec.control_plane_size)).chain(
        spec.pools
            .iter()
            .map(|pool| (pool.name.as_str(), pool.count, pool.size)),
    );
    pools
        .flat_map(|(pool, count, size)| {
            (0..count).map(move |index| DesiredNode {
                name: node_name(cluster, pool, index),
                pool: pool.to_string(),
                index,
                size,
            })
        })
        .collect()
}

fn may_start(node: &DesiredNode, first_server_up: bool, servers_up: bool) -> bool {
    match (node.is_first_server(), node.is_server()) {
        (true, _) => true,
        (false, true) => first_server_up,
        (false, false) => servers_up,
    }
}

pub fn plan(cluster: &str, spec: &ClusterSpec, observed: &[ObservedNode]) -> Plan {
    let desired = desired_nodes(cluster, spec);
    let existing: HashMap<&str, &ObservedNode> = observed
        .iter()
        .map(|node| (node.name.as_str(), node))
        .collect();
    let is_up = |node: &DesiredNode| {
        existing
            .get(node.name.as_str())
            .is_some_and(|found| found.status == RUNNING)
    };
    let first_server_up = desired.iter().any(|n| n.is_first_server() && is_up(n));
    let servers_up = desired.iter().filter(|n| n.is_server()).all(is_up);

    Plan {
        create: desired
            .iter()
            .filter(|node| !existing.contains_key(node.name.as_str()))
            .filter(|node| may_start(node, first_server_up, servers_up))
            .cloned()
            .collect(),
        remove: observed
            .iter()
            .filter(|found| !desired.iter().any(|node| node.name == found.name))
            .cloned()
            .collect(),
        ready: desired.iter().filter(|node| is_up(node)).count(),
        failed: observed.iter().filter(|node| node.status == FAILED).count(),
        desired: desired.len(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kubernetes::spec::tests::spec;

    fn observed(name: &str, status: &str) -> ObservedNode {
        ObservedNode {
            id: Uuid::new_v4(),
            name: name.into(),
            status: status.into(),
        }
    }

    fn created(plan: &Plan) -> Vec<&str> {
        plan.create.iter().map(|node| node.name.as_str()).collect()
    }

    #[test]
    fn the_first_server_starts_alone() {
        let next = plan("k", &spec(3, 2), &[]);

        assert_eq!(created(&next), ["k-server-0"]);
        assert_eq!(next.desired, 5);
    }

    #[test]
    fn servers_join_before_workers() {
        let first_up = [observed("k-server-0", "running")];
        assert_eq!(
            created(&plan("k", &spec(3, 1), &first_up)),
            ["k-server-1", "k-server-2"]
        );

        let servers_up =
            ["k-server-0", "k-server-1", "k-server-2"].map(|name| observed(name, "running"));
        assert_eq!(created(&plan("k", &spec(3, 1), &servers_up)), ["k-work-0"]);
    }

    #[test]
    fn an_interrupted_run_only_creates_what_is_missing() {
        let existing = [
            observed("k-server-0", "running"),
            observed("k-work-0", "pending"),
        ];

        let next = plan("k", &spec(1, 2), &existing);

        assert_eq!(created(&next), ["k-work-1"]);
        assert_eq!(next.ready, 1);
    }

    #[test]
    fn scaling_down_removes_the_highest_nodes_only() {
        let existing = ["k-server-0", "k-work-0", "k-work-1"].map(|name| observed(name, "running"));

        let next = plan("k", &spec(1, 1), &existing);

        assert!(next.create.is_empty());
        assert_eq!(next.remove.len(), 1);
        assert_eq!(next.remove[0].name, "k-work-1");
    }
}
