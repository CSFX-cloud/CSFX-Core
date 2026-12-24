use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::kubernetes::spec::NodeSize;
use crate::managed_services::quota::Resources;

pub const MIN_HA_NODES: u8 = 3;
const HA_REPLICAS: std::ops::RangeInclusive<u8> = 2..=4;
const MAX_RETENTION_DAYS: u8 = 35;
const MIN_CPU_MILLICORES: i32 = 1000;
const MIN_MEMORY_BYTES: i64 = 1 << 30;
const MAX_DISK_GB: i32 = 2048;
const MIN_DISK_GB: i32 = 10;
const MAX_IDENTIFIER_LENGTH: usize = 40;
const RESERVED_PREFIXES: [&str; 2] = ["pg_", "csfx_"];
const RESERVED_NAMES: [&str; 4] = ["postgres", "template0", "template1", "public"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tier {
    Single,
    Ha,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Restore {
    pub source_id: Uuid,
    pub target_time: NaiveDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Retirement {
    pub requested_at: NaiveDateTime,
    pub keep_until: NaiveDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatabaseSpec {
    pub version: String,
    pub tier: Tier,
    pub replicas: u8,
    #[serde(flatten)]
    pub size: NodeSize,
    pub synchronous: bool,
    pub pooler: bool,
    pub backup_retention_days: u8,
    pub database: String,
    pub owner: String,
    #[serde(default)]
    pub restore: Option<Restore>,
    #[serde(default)]
    pub retirement: Option<Retirement>,
}

fn is_identifier(name: &str) -> bool {
    let mut characters = name.chars();
    characters.next().is_some_and(|c| c.is_ascii_lowercase())
        && characters.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        && name.len() <= MAX_IDENTIFIER_LENGTH
        && !RESERVED_NAMES.contains(&name)
        && !RESERVED_PREFIXES
            .iter()
            .any(|prefix| name.starts_with(prefix))
}

impl DatabaseSpec {
    pub fn nodes(&self) -> u8 {
        self.replicas.saturating_add(1)
    }

    pub fn initial_nodes(&self) -> u8 {
        self.nodes().min(MIN_HA_NODES)
    }

    pub fn resources(&self) -> Resources {
        let mut wanted = Resources::default();
        if self.retirement.is_none() {
            wanted.add_node(
                self.size.cpu_millicores,
                self.size.memory_bytes,
                self.size.disk_gb,
                self.nodes(),
            );
        }
        wanted
    }

    pub fn validate(&self) -> Result<(), &'static str> {
        let replicas_fit = match self.tier {
            Tier::Single => self.replicas == 0,
            Tier::Ha => HA_REPLICAS.contains(&self.replicas),
        };
        if !replicas_fit {
            return Err("a single database has no replicas, a highly available one has 2 to 4");
        }
        if self.synchronous && self.tier == Tier::Single {
            return Err("synchronous replication needs a highly available database");
        }
        if self.size.cpu_millicores < MIN_CPU_MILLICORES {
            return Err("a database node needs at least 1000 millicores");
        }
        if self.size.memory_bytes < MIN_MEMORY_BYTES {
            return Err("a database node needs at least 1 GiB of memory");
        }
        if !(MIN_DISK_GB..=MAX_DISK_GB).contains(&self.size.disk_gb) {
            return Err("a database disk must be between 10 and 2048 GB");
        }
        if self.backup_retention_days > MAX_RETENTION_DAYS {
            return Err("backups are kept for at most 35 days");
        }
        if !is_identifier(&self.database) || !is_identifier(&self.owner) {
            return Err("database and owner must be lowercase identifiers that are not reserved");
        }
        Ok(())
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn spec(replicas: u8) -> DatabaseSpec {
        DatabaseSpec {
            version: "17".into(),
            tier: if replicas == 0 {
                Tier::Single
            } else {
                Tier::Ha
            },
            replicas,
            size: NodeSize {
                cpu_millicores: 1000,
                memory_bytes: 2 << 30,
                disk_gb: 20,
            },
            synchronous: false,
            pooler: true,
            backup_retention_days: 7,
            database: "app".into(),
            owner: "app".into(),
            restore: None,
            retirement: None,
        }
    }

    #[test]
    fn highly_available_databases_keep_an_etcd_majority() {
        assert!(spec(0).validate().is_ok());
        assert!(spec(2).validate().is_ok());
        let mut two_nodes = spec(1);
        assert!(two_nodes.validate().is_err());
        two_nodes.tier = Tier::Single;
        assert!(two_nodes.validate().is_err());
        assert_eq!(spec(4).initial_nodes(), 3);
    }

    #[test]
    fn names_cannot_reach_configuration_files_or_system_roles() {
        for hostile in [
            "postgres",
            "pg_x",
            "csfx_replication",
            "a b",
            "a\nb",
            "A",
            "",
        ] {
            let mut candidate = spec(0);
            candidate.owner = hostile.into();
            assert!(candidate.validate().is_err(), "{hostile:?}");
        }
    }
}
