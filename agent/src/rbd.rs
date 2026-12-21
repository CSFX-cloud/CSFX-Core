use anyhow::{anyhow, Context, Result};
use serde::Deserialize;
use std::path::Path;
use std::time::Duration;
use tokio::process::Command;
use tracing::info;

pub use units::{grow_filesystem, grow_filesystem_in_unit, map_device, run_in_unit, unmap_device};

mod local;
mod units;

const MAP_LOCK_TIMEOUT_SECS: u64 = 30;
const MAP_COMMAND_TIMEOUT: Duration = Duration::from_secs(60);
const BLKID_NO_SIGNATURE_EXIT_CODE: i32 = 2;

pub struct MappedImage {
    pub pool: String,
    pub image: String,
    pub device: String,
}

struct CephClientArgs {
    mon_hosts: String,
    keyring_path: Option<String>,
    client_name: String,
}

impl CephClientArgs {
    fn from_env() -> Self {
        let node_key = node_keyring_path().and_then(|path| {
            let client_name = keyring_client_name(&std::fs::read_to_string(&path).ok()?)?;
            Some((path, client_name))
        });
        let mut args = Self {
            mon_hosts: std::env::var("CEPH_MON_HOSTS")
                .unwrap_or_else(|_| "ceph-mon1:6789,ceph-mon2:6789,ceph-mon3:6789".to_string()),
            keyring_path: std::env::var("CEPH_KEYRING").ok(),
            client_name: std::env::var("CEPH_CLIENT_NAME").unwrap_or_else(|_| "csfx".to_string()),
        };
        if let Some((path, client_name)) = node_key {
            args.keyring_path = Some(path);
            args.client_name = client_name;
        }
        args
    }

    fn apply(&self, command: &mut Command) {
        command.arg("-m").arg(&self.mon_hosts);
        if let Some(ref keyring) = self.keyring_path {
            command.arg("--keyring").arg(keyring);
        }
        command
            .arg("--name")
            .arg(format!("client.{}", self.client_name));
    }
}

#[derive(Deserialize)]
pub struct NodeKey {
    client_name: String,
    key: String,
}

pub fn node_keyring_path() -> Option<String> {
    std::env::var("CEPH_NODE_KEYRING")
        .ok()
        .filter(|path| !path.is_empty())
}

fn render_keyring(key: &NodeKey) -> String {
    format!("[client.{}]\n\tkey = {}\n", key.client_name, key.key)
}

fn keyring_client_name(keyring: &str) -> Option<String> {
    let header = keyring.lines().next()?;
    let name = header.strip_prefix("[client.")?.strip_suffix(']')?;
    Some(name.to_string())
}

pub fn store_node_key(path: &str, key: &NodeKey) -> Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;

    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
        .context("Failed to open node keyring")?;
    file.write_all(render_keyring(key).as_bytes())
        .context("Failed to write node keyring")
}

async fn map_image(pool: &str, image: &str) -> Result<String> {
    info!(pool = %pool, image = %image, "Mapping RBD device");

    let ceph_args = CephClientArgs::from_env();
    let mut command = Command::new("rbd");
    command
        .arg("map")
        .arg(format!("{}/{}", pool, image))
        .arg("-o")
        .arg(format!("exclusive,lock_timeout={}", MAP_LOCK_TIMEOUT_SECS))
        .kill_on_drop(true);
    ceph_args.apply(&mut command);

    let output = tokio::time::timeout(MAP_COMMAND_TIMEOUT, command.output())
        .await
        .context("rbd map timed out")?
        .context("Failed to execute rbd map")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(anyhow!("rbd map failed: {}", stderr));
    }

    let device = String::from_utf8(output.stdout)
        .context("Invalid rbd map output")?
        .trim()
        .trim_matches('"')
        .to_string();

    info!(device = %device, "RBD device mapped");
    Ok(device)
}

async fn unmap_image_device(device: &str) -> Result<()> {
    info!(device = %device, "Unmapping RBD device");

    let ceph_args = CephClientArgs::from_env();
    let mut command = Command::new("rbd");
    command.arg("unmap").arg(device).kill_on_drop(true);
    ceph_args.apply(&mut command);

    let output = tokio::time::timeout(MAP_COMMAND_TIMEOUT, command.output())
        .await
        .context("rbd unmap timed out")?
        .context("Failed to execute rbd unmap")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(anyhow!("rbd unmap failed: {}", stderr));
    }

    Ok(())
}

fn ceph_configured() -> bool {
    std::env::var("CEPH_MON_HOSTS").is_ok_and(|hosts| !hosts.is_empty())
}

pub async fn list_mapped() -> Result<Vec<MappedImage>> {
    let mut mapped = match local::volume_dir() {
        Some(dir) => local::list_attached(&dir).await?,
        None => Vec::new(),
    };
    if ceph_configured() {
        mapped.extend(list_rbd_mapped().await?);
    }
    Ok(mapped)
}

async fn list_rbd_mapped() -> Result<Vec<MappedImage>> {
    let output = Command::new("rbd")
        .args(["showmapped", "--format", "json"])
        .output()
        .await
        .context("Failed to execute rbd showmapped")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(anyhow!("rbd showmapped failed: {}", stderr));
    }

    parse_showmapped(&output.stdout)
}

fn parse_showmapped(raw: &[u8]) -> Result<Vec<MappedImage>> {
    let parsed: serde_json::Value =
        serde_json::from_slice(raw).context("Invalid rbd showmapped output")?;

    let entries: Vec<&serde_json::Value> = match &parsed {
        serde_json::Value::Array(items) => items.iter().collect(),
        serde_json::Value::Object(items) => items.values().collect(),
        _ => return Err(anyhow!("Unexpected rbd showmapped output shape")),
    };

    Ok(entries
        .into_iter()
        .filter_map(|entry| {
            let pool = entry["pool"].as_str()?;
            let namespace = entry["namespace"].as_str().filter(|name| !name.is_empty());
            Some(MappedImage {
                pool: namespace.map_or_else(|| pool.to_string(), |name| format!("{pool}/{name}")),
                image: entry["name"].as_str()?.to_string(),
                device: entry["device"].as_str()?.to_string(),
            })
        })
        .collect())
}

pub async fn ensure_filesystem(device: &str, label: &str) -> Result<()> {
    let probe = Command::new("blkid")
        .args(["-p", device])
        .output()
        .await
        .context("Failed to execute blkid")?;

    match probe.status.code() {
        Some(0) => return Ok(()),
        Some(BLKID_NO_SIGNATURE_EXIT_CODE) => {}
        _ => {
            let stderr = String::from_utf8_lossy(&probe.stderr);
            return Err(anyhow!("blkid probe failed device={} {}", device, stderr));
        }
    }

    info!(device = %device, label = %label, "Formatting empty volume");

    let format = Command::new("mkfs.ext4")
        .args(["-q", "-L", label, device])
        .output()
        .await
        .context("Failed to execute mkfs.ext4")?;

    if !format.status.success() {
        let stderr = String::from_utf8_lossy(&format.stderr);
        return Err(anyhow!("mkfs.ext4 failed device={} {}", device, stderr));
    }

    Ok(())
}

const BYTES_PER_GB: u64 = 1_073_741_824;
const MB_PER_GB: u64 = 1024;

async fn device_bytes(device: &str) -> Result<u64> {
    let output = Command::new("blockdev")
        .args(["--getsize64", device])
        .output()
        .await
        .context("Failed to execute blockdev")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(anyhow!("blockdev failed device={} {}", device, stderr));
    }

    String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse()
        .context("Invalid blockdev output")
}

pub async fn grow_image_to(
    pool: &str,
    image: &str,
    device: &str,
    size_gb: u64,
    node_local: bool,
) -> Result<bool> {
    if device_bytes(device).await? >= size_gb * BYTES_PER_GB {
        return Ok(false);
    }

    if node_local {
        local::ensure_image_size(&local::required_dir()?, pool, image, size_gb).await?;
        units::start_image_unit(units::MAP_UNIT_PREFIX, pool, image).await?;
        return Ok(true);
    }

    info!(pool = %pool, image = %image, size_gb = size_gb, "Growing RBD image");

    let mut command = Command::new("rbd");
    command
        .arg("resize")
        .arg(format!("{}/{}", pool, image))
        .arg("--size")
        .arg((size_gb * MB_PER_GB).to_string())
        .kill_on_drop(true);
    CephClientArgs::from_env().apply(&mut command);

    let output = tokio::time::timeout(MAP_COMMAND_TIMEOUT, command.output())
        .await
        .context("rbd resize timed out")?
        .context("Failed to execute rbd resize")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(anyhow!("rbd resize failed: {}", stderr));
    }

    Ok(true)
}

const VOLUME_DEVICE_PREFIXES: [&str; 2] = ["/dev/rbd", "/dev/loop"];

pub fn is_volume_device(path: &Path) -> bool {
    let path = path.to_string_lossy();
    VOLUME_DEVICE_PREFIXES.iter().any(|prefix| {
        path.strip_prefix(prefix)
            .is_some_and(|index| !index.is_empty() && index.chars().all(|c| c.is_ascii_digit()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_array_output() {
        let raw = br#"[{"id":"0","pool":"csfx","namespace":"","name":"vol-1","snap":"-","device":"/dev/rbd0"}]"#;
        let mapped = parse_showmapped(raw).unwrap();
        assert_eq!(mapped.len(), 1);
        assert_eq!(mapped[0].pool, "csfx");
        assert_eq!(mapped[0].image, "vol-1");
        assert_eq!(mapped[0].device, "/dev/rbd0");
    }

    #[test]
    fn parses_legacy_object_output() {
        let raw = br#"{"0":{"pool":"csfx","name":"vol-1","snap":"-","device":"/dev/rbd0"}}"#;
        let mapped = parse_showmapped(raw).unwrap();
        assert_eq!(mapped[0].device, "/dev/rbd0");
    }

    #[test]
    fn rejects_invalid_output() {
        assert!(parse_showmapped(b"not json").is_err());
        assert!(parse_showmapped(b"42").is_err());
    }

    use crate::testing::FakeTools;

    #[tokio::test]
    async fn mapping_returns_the_trimmed_device_and_passes_ceph_arguments() {
        let tools = FakeTools::install(&[("rbd", "echo '\"/dev/rbd3\"'")]);

        let device = map_image("csfx", "vol-1").await.unwrap();

        assert_eq!(device, "/dev/rbd3");
        let call = &tools.calls("rbd")[0];
        assert!(call.starts_with("map csfx/vol-1 -o exclusive,lock_timeout=30 -m "));
        assert!(call.contains("--name client."));
    }

    #[tokio::test]
    async fn failed_mapping_reports_the_error_output() {
        let _tools = FakeTools::install(&[("rbd", "echo 'no such image' >&2\nexit 1")]);

        let error = map_image("csfx", "vol-1").await.unwrap_err().to_string();

        assert!(error.contains("rbd map failed"));
        assert!(error.contains("no such image"));
    }

    #[tokio::test]
    async fn unmapping_passes_the_device_and_surfaces_failures() {
        {
            let tools = FakeTools::install(&[("rbd", "exit 0")]);
            unmap_image_device("/dev/rbd3").await.unwrap();
            assert!(tools.calls("rbd")[0].starts_with("unmap /dev/rbd3 -m "));
        }
        let _tools = FakeTools::install(&[("rbd", "echo busy >&2\nexit 16")]);
        let error = unmap_image_device("/dev/rbd3")
            .await
            .unwrap_err()
            .to_string();
        assert!(error.contains("rbd unmap failed"));
    }

    #[tokio::test]
    async fn mapped_images_are_listed_from_showmapped() {
        {
            let tools = FakeTools::install(&[(
                "rbd",
                r#"echo '[{"pool":"csfx","name":"vol-1","device":"/dev/rbd0"}]'"#,
            )]);
            let mapped = list_rbd_mapped().await.unwrap();
            assert_eq!(mapped.len(), 1);
            assert_eq!(
                tools.calls("rbd"),
                vec!["showmapped --format json".to_string()]
            );
        }
        let _tools = FakeTools::install(&[("rbd", "echo down >&2\nexit 1")]);
        assert!(list_rbd_mapped()
            .await
            .err()
            .unwrap()
            .to_string()
            .contains("rbd showmapped failed"));
    }

    #[tokio::test]
    async fn formatted_devices_are_left_alone() {
        let tools = FakeTools::install(&[("blkid", "exit 0"), ("mkfs.ext4", "exit 0")]);

        ensure_filesystem("/dev/rbd0", "data").await.unwrap();

        assert_eq!(tools.calls("blkid"), vec!["-p /dev/rbd0".to_string()]);
        assert!(tools.calls("mkfs.ext4").is_empty());
    }

    #[tokio::test]
    async fn images_smaller_than_requested_are_resized() {
        let tools = FakeTools::install(&[("blockdev", "echo 5368709120"), ("rbd", "exit 0")]);

        assert!(grow_image_to("csfx", "vol-1", "/dev/loop0", 10, false)
            .await
            .unwrap());
        assert!(tools.calls("rbd")[0].starts_with("resize csfx/vol-1 --size 10240"));
    }

    #[tokio::test]
    async fn images_at_the_requested_size_are_left_alone() {
        let tools = FakeTools::install(&[("blockdev", "echo 10737418240"), ("rbd", "exit 0")]);

        assert!(!grow_image_to("csfx", "vol-1", "/dev/loop0", 10, false)
            .await
            .unwrap());
        assert!(tools.calls("rbd").is_empty());
    }

    #[test]
    fn only_numbered_rbd_and_loop_devices_are_volume_devices() {
        assert!(is_volume_device(Path::new("/dev/rbd0")));
        assert!(is_volume_device(Path::new("/dev/loop12")));
        assert!(!is_volume_device(Path::new("/dev/sda")));
        assert!(!is_volume_device(Path::new("/dev/rbd")));
        assert!(!is_volume_device(Path::new("/dev/loop-control")));
        assert!(!is_volume_device(Path::new("/dev/rbd0p1x")));
    }

    #[tokio::test]
    async fn empty_devices_are_formatted_with_a_label() {
        let tools = FakeTools::install(&[("blkid", "exit 2"), ("mkfs.ext4", "exit 0")]);

        ensure_filesystem("/dev/rbd0", "data").await.unwrap();

        assert_eq!(
            tools.calls("mkfs.ext4"),
            vec!["-q -L data /dev/rbd0".to_string()]
        );
    }

    #[tokio::test]
    async fn probe_and_format_failures_are_reported() {
        {
            let _tools =
                FakeTools::install(&[("blkid", "echo io >&2\nexit 4"), ("mkfs.ext4", "exit 0")]);
            let error = ensure_filesystem("/dev/rbd0", "data")
                .await
                .unwrap_err()
                .to_string();
            assert!(error.contains("blkid probe failed"));
        }
        let _tools =
            FakeTools::install(&[("blkid", "exit 2"), ("mkfs.ext4", "echo full >&2\nexit 1")]);
        let error = ensure_filesystem("/dev/rbd0", "data")
            .await
            .unwrap_err()
            .to_string();
        assert!(error.contains("mkfs.ext4 failed"));
    }

    #[test]
    fn namespaced_mappings_match_the_volume_pool() {
        let raw = br#"[{"pool":"csfx","namespace":"csfx","name":"v","device":"/dev/rbd1"}]"#;
        assert_eq!(parse_showmapped(raw).unwrap()[0].pool, "csfx/csfx");
    }

    #[test]
    fn node_keyrings_name_their_client() {
        let key = NodeKey {
            client_name: "csfx-node-ab".to_string(),
            key: "QUJD".to_string(),
        };
        let keyring = render_keyring(&key);
        assert_eq!(
            keyring_client_name(&keyring).as_deref(),
            Some("csfx-node-ab")
        );
    }
}
