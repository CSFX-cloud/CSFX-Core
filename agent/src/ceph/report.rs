use anyhow::{Context, Result};
use csfx_agent_api::ceph::{FreeDisk, StorageReport, DATA_MOUNT};
use serde::Deserialize;
use std::collections::HashSet;
use std::path::Path;
use sysinfo::Disks;

use crate::cmd;

const CEPH_ENV: &str = "/etc/csfx/ceph.env";
const IGNORED_PREFIXES: [&str; 5] = ["/dev/loop", "/dev/rbd", "/dev/zram", "/dev/sr", "/dev/ram"];

#[derive(Deserialize)]
struct Listing {
    blockdevices: Vec<BlockDevice>,
}

#[derive(Deserialize)]
struct BlockDevice {
    kname: String,
    pkname: Option<String>,
    path: String,
    size: u64,
    #[serde(rename = "type")]
    kind: String,
    fstype: Option<String>,
    mountpoint: Option<String>,
    ro: bool,
    rm: bool,
}

pub async fn collect() -> Result<StorageReport> {
    let listing = cmd::stdout(
        "lsblk",
        &[
            "--json",
            "--list",
            "--bytes",
            "--output",
            "KNAME,PKNAME,PATH,SIZE,TYPE,FSTYPE,MOUNTPOINT,RO,RM",
        ],
    )
    .await?;
    Ok(StorageReport {
        free_disks: free_disks(&listing)?,
        data_free_bytes: data_free_bytes(),
        has_cluster_secrets: Path::new(CEPH_ENV).exists(),
    })
}

fn free_disks(listing: &str) -> Result<Vec<FreeDisk>> {
    let listing: Listing = serde_json::from_str(listing).context("Invalid lsblk output")?;
    let parents: HashSet<&str> = listing
        .blockdevices
        .iter()
        .filter_map(|device| device.pkname.as_deref())
        .collect();
    Ok(listing
        .blockdevices
        .iter()
        .filter(|device| {
            device.kind == "disk"
                && device.fstype.is_none()
                && device.mountpoint.is_none()
                && !parents.contains(device.kname.as_str())
                && !device.ro
                && !device.rm
                && !IGNORED_PREFIXES
                    .iter()
                    .any(|prefix| device.path.starts_with(prefix))
        })
        .map(|device| FreeDisk {
            path: device.path.clone(),
            size_bytes: device.size,
        })
        .collect())
}

fn data_free_bytes() -> u64 {
    Disks::new_with_refreshed_list()
        .iter()
        .find(|disk| disk.mount_point() == Path::new(DATA_MOUNT))
        .map_or(0, |disk| disk.available_space())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_blank_unpartitioned_writable_fixed_disks_are_free() {
        let device = |kname: &str,
                      pkname: Option<&str>,
                      kind: &str,
                      fstype: Option<&str>,
                      extra: &str| {
            format!(
                r#"{{"kname": "{kname}", "pkname": {}, "path": "/dev/{kname}", "size": 53687091200, "type": "{kind}", "fstype": {}, {extra}}}"#,
                pkname.map_or("null".to_string(), |name| format!("\"{name}\"")),
                fstype.map_or("null".to_string(), |name| format!("\"{name}\"")),
            )
        };
        let plain = r#""mountpoint": null, "ro": false, "rm": false"#;
        let listing = format!(
            r#"{{"blockdevices": [{}]}}"#,
            [
                device("vda", None, "disk", None, plain),
                device(
                    "vda1",
                    Some("vda"),
                    "part",
                    Some("vfat"),
                    r#""mountpoint": "/boot", "ro": false, "rm": false"#
                ),
                device(
                    "vdb",
                    None,
                    "disk",
                    Some("ext4"),
                    r#""mountpoint": "/var/lib/csfx-data", "ro": false, "rm": false"#
                ),
                device("vdc", None, "disk", None, plain),
                device(
                    "vdd",
                    None,
                    "disk",
                    None,
                    r#""mountpoint": null, "ro": true, "rm": false"#
                ),
                device(
                    "sdx",
                    None,
                    "disk",
                    None,
                    r#""mountpoint": null, "ro": false, "rm": true"#
                ),
                device("loop3", None, "loop", None, plain),
                device("rbd0", None, "disk", None, plain),
                device("vde", None, "disk", Some("ceph_bluestore"), plain),
                device(
                    "vdf",
                    None,
                    "disk",
                    None,
                    r#""mountpoint": "/mnt", "ro": false, "rm": false"#
                ),
            ]
            .join(",")
        );
        assert_eq!(
            free_disks(&listing).unwrap(),
            vec![FreeDisk {
                path: "/dev/vdc".to_string(),
                size_bytes: 53687091200
            }]
        );
        assert!(free_disks("garbage").is_err());
    }
}
