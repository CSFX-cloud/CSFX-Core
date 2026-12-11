use anyhow::{Context, Result};
use nix::mount::{MsFlags, mount, umount};
use nix::unistd::sync;
use tracing::{error, info};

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
            return Ok(());
        }
    }

    anyhow::bail!(
        "failed to mount device {} with any known filesystem type",
        volume.device
    )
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
