use super::plan::SERVER_POOL;
use crate::managed_services::quota::Resources;
use serde::{Deserialize, Serialize};
use shared::validate::is_dns_label;
use std::collections::{BTreeMap, HashSet};

pub const CONTROL_PLANE_SIZES: [u8; 2] = [1, 3];
const MAX_POOLS: usize = 5;
pub const MAX_POOL_NODES: u8 = 32;
const MAX_POOL_NAME_LENGTH: usize = 16;
const MIN_NODE_CPU_MILLICORES: i32 = 1000;
const MIN_NODE_MEMORY_BYTES: i64 = 2 << 30;
const MIN_SERVER_MEMORY_BYTES: i64 = 4 << 30;
const MIN_NODE_DISK_GB: i32 = 10;
const MAX_NODE_DISK_GB: i32 = 2048;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Managed,
    Unmanaged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeSize {
    pub cpu_millicores: i32,
    pub memory_bytes: i64,
    pub disk_gb: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodePool {
    pub name: String,
    pub count: u8,
    #[serde(flatten)]
    pub size: NodeSize,
    #[serde(default)]
    pub labels: BTreeMap<String, String>,
    #[serde(default)]
    pub taints: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClusterSpec {
    pub mode: Mode,
    pub version: String,
    pub control_plane: u8,
    pub control_plane_size: NodeSize,
    #[serde(default)]
    pub pools: Vec<NodePool>,
}

fn validate_size(size: NodeSize) -> Result<(), &'static str> {
    if size.cpu_millicores < MIN_NODE_CPU_MILLICORES {
        return Err("a node needs at least 1000 millicores");
    }
    if size.memory_bytes < MIN_NODE_MEMORY_BYTES {
        return Err("a node needs at least 2 GiB of memory");
    }
    if !(MIN_NODE_DISK_GB..=MAX_NODE_DISK_GB).contains(&size.disk_gb) {
        return Err("a node disk must be between 10 and 2048 GB");
    }
    Ok(())
}

fn is_label_text(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 63
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./".contains(c))
}

fn is_taint(taint: &str) -> bool {
    let Some((pair, effect)) = taint.split_once(':') else {
        return false;
    };
    let (key, value) = pair.split_once('=').unwrap_or((pair, "v"));
    is_label_text(key)
        && is_label_text(value)
        && ["NoSchedule", "PreferNoSchedule", "NoExecute"].contains(&effect)
}

fn validate_pool(pool: &NodePool) -> Result<(), &'static str> {
    if !is_dns_label(&pool.name, false) || pool.name.len() > MAX_POOL_NAME_LENGTH {
        return Err("pool name must be a lowercase dns label of at most 16 characters");
    }
    if pool.name == SERVER_POOL {
        return Err("the pool name server is reserved");
    }
    if pool.count > MAX_POOL_NODES {
        return Err("a pool holds at most 32 nodes");
    }
    if !pool
        .labels
        .iter()
        .all(|(key, value)| is_label_text(key) && is_label_text(value))
    {
        return Err("labels may only contain letters, digits, dash, dot, slash and underscore");
    }
    if !pool.taints.iter().all(|taint| is_taint(taint)) {
        return Err("taints must look like key=value:NoSchedule");
    }
    validate_size(pool.size)
}

impl ClusterSpec {
    pub fn resources(&self) -> Resources {
        let mut wanted = Resources::default();
        for (size, count) in self.node_sizes() {
            wanted.add_node(size.cpu_millicores, size.memory_bytes, size.disk_gb, count);
        }
        wanted
    }

    pub fn validate(&self) -> Result<(), &'static str> {
        if !CONTROL_PLANE_SIZES.contains(&self.control_plane) {
            return Err("the control plane has 1 or 3 servers");
        }
        if self.pools.len() > MAX_POOLS {
            return Err("a cluster holds at most 5 node pools");
        }
        let mut names = HashSet::new();
        if !self.pools.iter().all(|pool| names.insert(&pool.name)) {
            return Err("pool names must be unique");
        }
        validate_size(self.control_plane_size)?;
        if self.control_plane_size.memory_bytes < MIN_SERVER_MEMORY_BYTES {
            return Err("a control plane node needs at least 4 GiB of memory");
        }
        self.pools.iter().try_for_each(validate_pool)
    }

    pub fn node_sizes(&self) -> impl Iterator<Item = (NodeSize, u8)> + '_ {
        std::iter::once((self.control_plane_size, self.control_plane))
            .chain(self.pools.iter().map(|pool| (pool.size, pool.count)))
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn spec(control_plane: u8, workers: u8) -> ClusterSpec {
        let size = NodeSize {
            cpu_millicores: 2000,
            memory_bytes: 4 << 30,
            disk_gb: 40,
        };
        ClusterSpec {
            mode: Mode::Managed,
            version: "v1.34".into(),
            control_plane,
            control_plane_size: size,
            pools: vec![NodePool {
                name: "work".into(),
                count: workers,
                size,
                labels: BTreeMap::new(),
                taints: Vec::new(),
            }],
        }
    }

    #[test]
    fn control_planes_are_one_or_three_servers() {
        assert!(spec(1, 0).validate().is_ok());
        assert!(spec(3, 2).validate().is_ok());
        assert!(spec(2, 2).validate().is_err());
    }

    #[test]
    fn pool_metadata_cannot_break_out_of_the_node_config() {
        let mut hostile = spec(1, 1);
        hostile.pools[0]
            .labels
            .insert("a".into(), "b\nserver: https://evil".into());
        assert!(hostile.validate().is_err());
        let mut taint = spec(1, 1);
        taint.pools[0].taints = vec!["a=b:NoSchedule".into()];
        assert!(taint.validate().is_ok());
        taint.pools[0].taints = vec!["a=b:Never".into()];
        assert!(taint.validate().is_err());
    }
}
