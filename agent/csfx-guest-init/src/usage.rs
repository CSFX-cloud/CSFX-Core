use nix::sys::statvfs::statvfs;
use serde::Serialize;
use std::os::unix::fs::MetadataExt;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio_vsock::VsockListener;
use tracing::{error, warn};

use crate::container::{CONTAINER_BUNDLE_PATH, CONTAINER_ROOTFS_DIR};
use crate::volumes::volume_mount_points;

pub(crate) const USAGE_TOP_ENTRIES: usize = 5;
pub(crate) const USAGE_CACHE_TTL: Duration = Duration::from_secs(30);
pub(crate) const BLOCK_BYTES: u64 = 512;

#[derive(Serialize, Clone)]
pub(crate) struct UsageEntry {
    pub(crate) name: String,
    pub(crate) bytes: u64,
}

#[derive(Serialize, Clone)]
pub(crate) struct VolumeUsage {
    pub(crate) mount_path: String,
    pub(crate) used_bytes: u64,
    pub(crate) total_bytes: u64,
    pub(crate) entries: Vec<UsageEntry>,
}

pub(crate) static USAGE_CACHE: std::sync::Mutex<Option<(std::time::Instant, Vec<VolumeUsage>)>> =
    std::sync::Mutex::new(None);

pub(crate) fn allocated_bytes(path: &std::path::Path) -> u64 {
    let Ok(metadata) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    let own = metadata.blocks() * BLOCK_BYTES;
    if !metadata.is_dir() {
        return own;
    }
    let Ok(children) = std::fs::read_dir(path) else {
        return own;
    };
    own + children
        .flatten()
        .map(|child| allocated_bytes(&child.path()))
        .sum::<u64>()
}

pub(crate) fn top_level_entries(mount_point: &str) -> Vec<UsageEntry> {
    let Ok(children) = std::fs::read_dir(mount_point) else {
        return Vec::new();
    };
    let mut entries: Vec<UsageEntry> = children
        .flatten()
        .map(|child| UsageEntry {
            name: child.file_name().to_string_lossy().into_owned(),
            bytes: allocated_bytes(&child.path()),
        })
        .filter(|entry| entry.bytes > 0)
        .collect();
    entries.sort_by_key(|entry| std::cmp::Reverse(entry.bytes));
    entries.truncate(USAGE_TOP_ENTRIES);
    entries
}

pub(crate) fn cached_volume_usage() -> Vec<VolumeUsage> {
    let mut cache = USAGE_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((taken_at, usage)) = cache.as_ref()
        && taken_at.elapsed() < USAGE_CACHE_TTL
    {
        return usage.clone();
    }
    let usage = read_volume_usage();
    *cache = Some((std::time::Instant::now(), usage.clone()));
    usage
}

pub(crate) fn read_volume_usage() -> Vec<VolumeUsage> {
    let rootfs = format!("{CONTAINER_BUNDLE_PATH}/{CONTAINER_ROOTFS_DIR}");
    volume_mount_points()
        .into_iter()
        .filter_map(|mount_point| {
            let stats = statvfs(mount_point.as_str()).ok()?;
            let block_size = stats.fragment_size() as u64;
            let total_bytes = stats.blocks() as u64 * block_size;
            let free_bytes = stats.blocks_free() as u64 * block_size;
            let mount_path = mount_point.strip_prefix(&rootfs)?.to_string();
            Some(VolumeUsage {
                mount_path,
                used_bytes: total_bytes.saturating_sub(free_bytes),
                total_bytes,
                entries: top_level_entries(&mount_point),
            })
        })
        .collect()
}

pub(crate) async fn serve_usage(listener: VsockListener) {
    loop {
        let (mut stream, _) = match listener.accept().await {
            Ok(conn) => conn,
            Err(e) => {
                error!(error = %e, "Failed to accept usage connection");
                continue;
            }
        };
        let usage = tokio::task::spawn_blocking(cached_volume_usage)
            .await
            .unwrap_or_default();
        let payload = match serde_json::to_vec(&usage) {
            Ok(payload) => payload,
            Err(e) => {
                error!(error = %e, "Failed to encode volume usage");
                continue;
            }
        };
        if let Err(e) = stream.write_all(&payload).await {
            warn!(error = %e, "Failed to write volume usage");
        }
    }
}
