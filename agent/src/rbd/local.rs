use anyhow::{anyhow, ensure, Context, Result};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use tokio::process::Command;
use tracing::info;

use super::{MappedImage, BYTES_PER_GB};

const VOLUME_DIR_ENV: &str = "CSFX_LOCAL_VOLUME_DIR";
const IMAGE_EXTENSION: &str = ".img";

pub fn volume_dir() -> Option<PathBuf> {
    std::env::var_os(VOLUME_DIR_ENV)
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
}

pub fn required_dir() -> Result<PathBuf> {
    volume_dir().context("local volumes are not configured on this node")
}

pub fn holds_image(pool: &str, image: &str) -> bool {
    volume_dir().is_some_and(|dir| image_path(&dir, pool, image).is_file())
}

pub fn is_loop_device(device: &str) -> bool {
    device.starts_with("/dev/loop")
}

fn image_path(dir: &Path, pool: &str, image: &str) -> PathBuf {
    dir.join(pool).join(format!("{image}{IMAGE_EXTENSION}"))
}

pub async fn ensure_image_size(dir: &Path, pool: &str, image: &str, size_gb: u64) -> Result<bool> {
    ensure!(size_gb > 0, "local volume {pool}/{image} has no size");
    let path = image_path(dir, pool, image);
    let parent = path.parent().context("local volume path has no parent")?;
    tokio::fs::create_dir_all(parent)
        .await
        .with_context(|| format!("Failed to create {parent:?}"))?;
    let file = tokio::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .await
        .with_context(|| format!("Failed to open local volume {path:?}"))?;
    let wanted = size_gb * BYTES_PER_GB;
    if file.metadata().await?.len() >= wanted {
        return Ok(false);
    }
    file.set_len(wanted)
        .await
        .with_context(|| format!("Failed to size local volume {path:?}"))?;
    info!(pool = %pool, image = %image, size_gb, "Local volume image sized");
    Ok(true)
}

pub async fn attach(dir: &Path, pool: &str, image: &str) -> Result<()> {
    let path = image_path(dir, pool, image);
    ensure!(path.is_file(), "local volume image {path:?} does not exist");
    let existing = list_attached(dir)
        .await?
        .into_iter()
        .find(|mapped| mapped.pool == pool && mapped.image == image);
    if let Some(mapped) = existing {
        return losetup(&["--set-capacity", &mapped.device]).await.map(drop);
    }
    let device = losetup(&["--find", "--show", &path.to_string_lossy()]).await?;
    info!(pool = %pool, image = %image, device = %device.trim(), "Local volume attached");
    Ok(())
}

pub async fn detach(device: &str) -> Result<()> {
    losetup(&["--detach", device]).await.map(drop)
}

pub async fn list_attached(dir: &Path) -> Result<Vec<MappedImage>> {
    let raw = losetup(&["--list", "--json", "--output", "NAME,BACK-FILE"]).await?;
    parse_loop_devices(dir, &raw)
}

async fn losetup(args: &[&str]) -> Result<String> {
    let output = Command::new("losetup")
        .args(args)
        .output()
        .await
        .context("Failed to execute losetup")?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(anyhow!("losetup failed args={args:?} {}", stderr.trim()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[derive(Deserialize)]
struct LoopList {
    #[serde(default)]
    loopdevices: Vec<LoopDevice>,
}

#[derive(Deserialize)]
struct LoopDevice {
    name: String,
    #[serde(rename = "back-file")]
    back_file: Option<String>,
}

fn parse_loop_devices(dir: &Path, raw: &str) -> Result<Vec<MappedImage>> {
    if raw.trim().is_empty() {
        return Ok(Vec::new());
    }
    let list: LoopList = serde_json::from_str(raw).context("Invalid losetup output")?;
    Ok(list
        .loopdevices
        .into_iter()
        .filter_map(|device| {
            let back_file = PathBuf::from(device.back_file?);
            let relative = back_file.strip_prefix(dir).ok()?.to_str()?;
            let (pool, file) = relative.rsplit_once('/')?;
            Some(MappedImage {
                pool: pool.to_string(),
                image: file.strip_suffix(IMAGE_EXTENSION)?.to_string(),
                device: device.name,
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::FakeTools;

    fn temp_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("csfx-local-volume-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn only_images_below_the_volume_dir_are_listed() {
        let raw = r#"{"loopdevices":[
            {"name":"/dev/loop0","back-file":"/vol/csfx/csfx-vol-a.img"},
            {"name":"/dev/loop1","back-file":"/var/lib/snapd/core.snap"},
            {"name":"/dev/loop2","back-file":"/vol/csfx/gone.img (deleted)"},
            {"name":"/dev/loop3","back-file":null}
        ]}"#;
        let mapped = parse_loop_devices(Path::new("/vol"), raw).unwrap();
        assert_eq!(mapped.len(), 1);
        assert_eq!(mapped[0].pool, "csfx");
        assert_eq!(mapped[0].image, "csfx-vol-a");
        assert_eq!(mapped[0].device, "/dev/loop0");
        assert!(parse_loop_devices(Path::new("/vol"), "")
            .unwrap()
            .is_empty());
        assert!(parse_loop_devices(Path::new("/vol"), "nope").is_err());
    }

    #[tokio::test]
    async fn images_are_created_sparse_and_only_ever_grow() {
        let dir = temp_dir();
        assert!(ensure_image_size(&dir, "csfx", "v", 2).await.unwrap());
        assert!(!ensure_image_size(&dir, "csfx", "v", 1).await.unwrap());
        let path = image_path(&dir, "csfx", "v");
        assert_eq!(std::fs::metadata(&path).unwrap().len(), 2 * BYTES_PER_GB);
        assert!(ensure_image_size(&dir, "csfx", "v", 0).await.is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn attach_sets_up_a_new_device_or_refreshes_an_attached_one() {
        let dir = temp_dir();
        ensure_image_size(&dir, "csfx", "v", 1).await.unwrap();
        let listed = format!(
            r#"{{"loopdevices":[{{"name":"/dev/loop4","back-file":"{}/csfx/v.img"}}]}}"#,
            dir.display()
        );
        {
            let tools = FakeTools::install(&[(
                "losetup",
                r#"case "$1" in --list) echo '{"loopdevices":[]}';; *) echo /dev/loop4;; esac"#,
            )]);
            attach(&dir, "csfx", "v").await.unwrap();
            assert!(tools.calls("losetup")[1].starts_with("--find --show "));
        }
        let script = format!("case \"$1\" in --list) echo '{listed}';; esac");
        let tools = FakeTools::install(&[("losetup", &script)]);
        attach(&dir, "csfx", "v").await.unwrap();
        assert_eq!(tools.calls("losetup")[1], "--set-capacity /dev/loop4");
        assert!(attach(&dir, "csfx", "missing").await.is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
