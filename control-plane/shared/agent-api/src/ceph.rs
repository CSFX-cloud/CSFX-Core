use serde::{Deserialize, Serialize};

pub const DATA_MOUNT: &str = "/var/lib/csfx-data";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FreeDisk {
    pub path: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageReport {
    pub free_disks: Vec<FreeDisk>,
    pub data_free_bytes: u64,
    pub has_cluster_secrets: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CephMon {
    pub id: String,
    pub addr: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OsdBacking {
    Device { path: String },
    File { size_bytes: u64 },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OsdPlan {
    pub id: u32,
    pub uuid: String,
    pub key: String,
    pub backing: OsdBacking,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CephNodePlan {
    pub fsid: String,
    pub public_addr: String,
    pub mons: Vec<CephMon>,
    pub mon_id: Option<String>,
    pub osd: Option<OsdPlan>,
    pub admin: bool,
}

impl CephNodePlan {
    pub fn mon_host(&self) -> String {
        self.mons
            .iter()
            .map(|mon| mon.addr.as_str())
            .collect::<Vec<_>>()
            .join(",")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plans_round_trip_with_tagged_backings() {
        let plan = CephNodePlan {
            fsid: "f".to_string(),
            public_addr: "10.100.0.2".to_string(),
            mons: vec![
                CephMon {
                    id: "a".to_string(),
                    addr: "10.100.0.2".to_string(),
                },
                CephMon {
                    id: "b".to_string(),
                    addr: "10.100.0.3".to_string(),
                },
            ],
            mon_id: Some("a".to_string()),
            osd: Some(OsdPlan {
                id: 0,
                uuid: "u".to_string(),
                key: "k".to_string(),
                backing: OsdBacking::File { size_bytes: 1 },
            }),
            admin: true,
        };
        let json = serde_json::to_value(&plan).unwrap();
        assert_eq!(json["osd"]["backing"]["kind"], "file");
        assert_eq!(serde_json::from_value::<CephNodePlan>(json).unwrap(), plan);
        assert_eq!(plan.mon_host(), "10.100.0.2,10.100.0.3");
    }
}
