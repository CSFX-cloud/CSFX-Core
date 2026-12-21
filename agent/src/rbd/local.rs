use anyhow::{ensure, Context, Result};
use std::path::{Path, PathBuf};
use tracing::info;

use super::{MappedImage, BYTES_PER_GB};
use crate::loop_image::{self, LoopEntry};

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
    let grew =
        loop_image::ensure_len(&image_path(dir, pool, image), size_gb * BYTES_PER_GB).await?;
    if grew {
        info!(pool = %pool, image = %image, size_gb, "Local volume image sized");
    }
    Ok(grew)
}

pub async fn attach(dir: &Path, pool: &str, image: &str) -> Result<()> {
    let path = image_path(dir, pool, image);
    ensure!(path.is_file(), "local volume image {path:?} does not exist");
    let device = loop_image::attach(&path).await?;
    info!(pool = %pool, image = %image, device = %device, "Local volume attached");
    Ok(())
}

pub async fn detach(device: &str) -> Result<()> {
    loop_image::detach(device).await
}

pub async fn list_attached(dir: &Path) -> Result<Vec<MappedImage>> {
    Ok(mapped_images(dir, loop_image::list().await?))
}

fn mapped_images(dir: &Path, entries: Vec<LoopEntry>) -> Vec<MappedImage> {
    entries
        .into_iter()
        .filter_map(|entry| {
            let relative = entry.back_file.strip_prefix(dir).ok()?.to_str()?;
            let (pool, file) = relative.rsplit_once('/')?;
            Some(MappedImage {
                pool: pool.to_string(),
                image: file.strip_suffix(IMAGE_EXTENSION)?.to_string(),
                device: entry.device,
            })
        })
        .collect()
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
        let entry = |device: &str, file: &str| LoopEntry {
            device: device.to_string(),
            back_file: PathBuf::from(file),
            backing: None,
        };
        let mapped = mapped_images(
            Path::new("/vol"),
            vec![
                entry("/dev/loop0", "/vol/csfx/csfx-vol-a.img"),
                entry("/dev/loop1", "/var/lib/snapd/core.snap"),
                entry("/dev/loop2", "/vol/csfx/gone.img (deleted)"),
            ],
        );
        assert_eq!(mapped.len(), 1);
        assert_eq!(mapped[0].pool, "csfx");
        assert_eq!(mapped[0].image, "csfx-vol-a");
        assert_eq!(mapped[0].device, "/dev/loop0");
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
