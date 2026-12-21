use anyhow::{Context, Result};
use nix::mount::{MsFlags, mount, umount};
use nix::unistd::sync;
use tracing::{error, info, warn};

use crate::container::{CONTAINER_BUNDLE_PATH, CONTAINER_ROOTFS_DIR};
use crate::mmds::MmdsVolume;

pub(crate) fn mount_volume(volume: &MmdsVolume) -> Result<()> {
    let container_relative_path = volume.mount_path.trim_start_matches('/');
    let host_mount_path = std::path::Path::new(CONTAINER_BUNDLE_PATH)
        .join(CONTAINER_ROOTFS_DIR)
        .join(container_relative_path);

    std::fs::create_dir_all(&host_mount_path)
        .with_context(|| format!("Failed to create mount path {:?}", host_mount_path))?;

    for fstype in ["ext4", "xfs", "btrfs"] {
        if mount(
            Some(volume.device.as_str()),
            &host_mount_path,
            Some(fstype),
            MsFlags::empty(),
            None::<&str>,
        )
        .is_ok()
        {
            info!(device = %volume.device, mount_path = ?host_mount_path, fstype = %fstype, "Volume mounted");
            match remove_fresh_lost_and_found(&host_mount_path) {
                Ok(true) => {
                    info!(mount_path = ?host_mount_path, "Empty lost+found removed from fresh volume")
                }
                Ok(false) => {}
                Err(e) => {
                    warn!(mount_path = ?host_mount_path, error = %e, "Failed to clear fresh volume")
                }
            }
            return Ok(());
        }
    }

    anyhow::bail!(
        "failed to mount device {} with any known filesystem type",
        volume.device
    )
}

fn remove_fresh_lost_and_found(mount_path: &std::path::Path) -> std::io::Result<bool> {
    let mut entries = std::fs::read_dir(mount_path)?;
    let only_lost_and_found = matches!(
        (entries.next(), entries.next()),
        (Some(Ok(entry)), None) if entry.file_name() == "lost+found"
    );
    if !only_lost_and_found {
        return Ok(false);
    }
    std::fs::remove_dir(mount_path.join("lost+found"))?;
    Ok(true)
}

pub(crate) fn volume_mount_points() -> Vec<String> {
    let mounts = std::fs::read_to_string("/proc/self/mounts").unwrap_or_default();
    mounts
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let device = fields.next()?;
            let mount_point = fields.next()?;
            let is_volume =
                device.starts_with("/dev/vd") && mount_point.starts_with(CONTAINER_BUNDLE_PATH);
            is_volume.then(|| mount_point.to_string())
        })
        .collect()
}

pub(crate) fn flush_volumes() {
    sync();
    for mount_point in volume_mount_points().into_iter().rev() {
        match umount(mount_point.as_str()) {
            Ok(()) => info!(mount_point = %mount_point, "Volume unmounted"),
            Err(e) => error!(mount_point = %mount_point, error = %e, "Failed to unmount volume"),
        }
    }
    sync();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh_dir(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("csfx-guest-volume-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("lost+found")).unwrap();
        dir
    }

    #[test]
    fn a_lone_empty_lost_and_found_is_removed() {
        let dir = fresh_dir("lone");
        assert!(remove_fresh_lost_and_found(&dir).unwrap());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        assert!(!remove_fresh_lost_and_found(&dir).unwrap());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn volumes_with_data_or_recovered_files_are_left_alone() {
        let dir = fresh_dir("data");
        std::fs::write(dir.join("PG_VERSION"), "16").unwrap();
        assert!(!remove_fresh_lost_and_found(&dir).unwrap());
        std::fs::remove_file(dir.join("PG_VERSION")).unwrap();
        std::fs::write(dir.join("lost+found").join("#12"), "x").unwrap();
        assert!(remove_fresh_lost_and_found(&dir).is_err());
        assert!(dir.join("lost+found").join("#12").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
