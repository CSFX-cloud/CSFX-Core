use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;
use tracing::{info, warn};

use super::Reconciler;
use crate::state::Phase;
use crate::{client, rbd};

const VOLUME_MAP_TIMEOUT: Duration = Duration::from_secs(300);
const MANAGED_IMAGE_PREFIX: &str = "csfx-vol-";
const WAITING_FOR_VOLUMES: &str = "Waiting for volumes to be mounted";

pub type MountedVolumes = Arc<Mutex<HashMap<String, String>>>;
pub type VolumeFailures = Arc<Mutex<HashMap<String, VolumeFailure>>>;

pub struct VolumeFailure {
    reason: String,
    since: Instant,
}

impl Reconciler {
    pub(super) async fn process_volumes(&self) -> Option<Vec<client::AssignedVolume>> {
        let volumes = match self.client.fetch_assigned_volumes().await {
            Ok(volumes) => volumes,
            Err(e) => {
                warn!(error = %e, "Failed to fetch assigned volumes");
                if let Some(cached) = self.local_state.volumes().await {
                    self.map_missing_volumes(&cached).await;
                }
                return None;
            }
        };

        self.local_state.confirm_volumes(&volumes).await;
        self.refresh_node_key(&volumes).await;
        self.map_missing_volumes(&volumes).await;
        grow_mapped_volumes(&volumes, &self.volumes).await;
        Some(volumes)
    }

    async fn refresh_node_key(&self, volumes: &[client::AssignedVolume]) {
        let Some(path) = rbd::node_keyring_path() else {
            return;
        };
        let mounted = self.volumes.lock().await;
        if volumes
            .iter()
            .filter(|volume| !volume.node_local)
            .all(|volume| mounted.contains_key(&volume.id))
        {
            return;
        }
        drop(mounted);
        let stored = match self.client.fetch_ceph_key().await {
            Ok(key) => rbd::store_node_key(&path, &key),
            Err(e) => Err(e),
        };
        if let Err(e) = stored {
            warn!(error = %e, "Failed to refresh the ceph node key");
        }
    }

    pub(super) async fn release_unassigned_volumes(&self, assigned: &[client::AssignedVolume]) {
        let assigned_ids: HashSet<&str> = assigned.iter().map(|v| v.id.as_str()).collect();
        self.volume_failures
            .lock()
            .await
            .retain(|volume_id, _| assigned_ids.contains(volume_id.as_str()));

        let stale: Vec<(String, String)> = self
            .volumes
            .lock()
            .await
            .iter()
            .filter(|(volume_id, _)| !assigned_ids.contains(volume_id.as_str()))
            .map(|(volume_id, device)| (volume_id.clone(), device.clone()))
            .collect();

        for (volume_id, device) in stale {
            if let Err(e) = rbd::unmap_device(&device).await {
                warn!(volume_id = %volume_id, device = %device, error = %e, "Failed to unmap RBD device");
                continue;
            }
            self.volumes.lock().await.remove(&volume_id);
            info!(volume_id = %volume_id, "Volume released");
        }
    }

    pub(super) async fn release_orphaned_mappings(&self, assigned: &[client::AssignedVolume]) {
        if self.mappings_checked.load(Ordering::SeqCst) {
            return;
        }
        let mapped = match rbd::list_mapped().await {
            Ok(mapped) => mapped,
            Err(e) => {
                warn!(error = %e, "Failed to list mapped volume devices");
                return;
            }
        };
        let mut all_released = true;
        for orphan in mapped.iter().filter(|image| is_orphaned(image, assigned)) {
            match rbd::unmap_device(&orphan.device).await {
                Ok(()) => {
                    info!(pool = %orphan.pool, image = %orphan.image, "Released volume mapped by an earlier agent run");
                }
                Err(e) => {
                    warn!(pool = %orphan.pool, image = %orphan.image, error = %e, "Failed to release orphaned volume");
                    all_released = false;
                }
            }
        }
        self.mappings_checked.store(all_released, Ordering::SeqCst);
    }

    pub(super) async fn volumes_ready(&self, workload: &client::AssignedWorkload) -> bool {
        let Some(mounts) = &workload.volume_mounts else {
            return true;
        };
        let mounted = self.volumes.lock().await;
        mounts
            .iter()
            .all(|mount| mounted.contains_key(&mount.volume_id))
    }

    pub(super) async fn volume_wait(&self, workload: &client::AssignedWorkload) -> (Phase, String) {
        let failures = self.volume_failures.lock().await;
        let failure = workload.volume_mounts.iter().flatten().find_map(|mount| {
            failures
                .get(&mount.volume_id)
                .map(|failure| (&mount.volume_id, failure))
        });
        let Some((volume_id, failure)) = failure else {
            return (Phase::Scheduled, WAITING_FOR_VOLUMES.to_string());
        };
        let phase = if failure.since.elapsed() >= VOLUME_MAP_TIMEOUT {
            Phase::Failed
        } else {
            Phase::Scheduled
        };
        let reason = format!("Volume {volume_id} could not be mapped: {}", failure.reason);
        (phase, reason)
    }

    async fn map_missing_volumes(&self, volumes: &[client::AssignedVolume]) {
        let missing: Vec<&client::AssignedVolume> = {
            let mounted = self.volumes.lock().await;
            volumes
                .iter()
                .filter(|volume| !mounted.contains_key(&volume.id))
                .collect()
        };
        if missing.is_empty() {
            return;
        }

        let existing = match rbd::list_mapped().await {
            Ok(mapped) => mapped,
            Err(e) => {
                warn!(error = %e, "Failed to list mapped volume devices");
                for volume in missing {
                    self.record_volume_failure(&volume.id, format!("{e:#}"))
                        .await;
                }
                return;
            }
        };

        for volume in missing {
            match attach_volume_device(volume, &existing).await {
                Ok(device) => {
                    self.volume_failures.lock().await.remove(&volume.id);
                    self.volumes.lock().await.insert(volume.id.clone(), device);
                }
                Err(e) => {
                    warn!(volume_id = %volume.id, error = %e, "Failed to attach volume device");
                    self.record_volume_failure(&volume.id, format!("{e:#}"))
                        .await;
                }
            }
        }
    }

    async fn record_volume_failure(&self, volume_id: &str, reason: String) {
        self.volume_failures
            .lock()
            .await
            .entry(volume_id.to_string())
            .and_modify(|failure| failure.reason.clone_from(&reason))
            .or_insert_with(|| VolumeFailure {
                reason,
                since: Instant::now(),
            });
    }
}

fn is_orphaned(mapped: &rbd::MappedImage, assigned: &[client::AssignedVolume]) -> bool {
    mapped.image.starts_with(MANAGED_IMAGE_PREFIX)
        && !assigned
            .iter()
            .any(|volume| volume.pool == mapped.pool && volume.image_name == mapped.image)
}

async fn grow_mapped_volumes(volumes: &[client::AssignedVolume], mounted: &MountedVolumes) {
    for volume in volumes.iter().filter(|volume| volume.size_gb > 0) {
        let Some(device) = mounted.lock().await.get(&volume.id).cloned() else {
            continue;
        };
        if let Err(e) = rbd::grow_image_to(
            &volume.pool,
            &volume.image_name,
            &device,
            volume.size_gb as u64,
            volume.node_local,
        )
        .await
        {
            warn!(volume_id = %volume.id, device = %device, error = %e, "Failed to grow volume image");
        }
    }
}

async fn attach_volume_device(
    volume: &client::AssignedVolume,
    existing: &[rbd::MappedImage],
) -> anyhow::Result<String> {
    let adopted = existing
        .iter()
        .find(|mapped| mapped.pool == volume.pool && mapped.image == volume.image_name);

    let device = match adopted {
        Some(mapped) => mapped.device.clone(),
        None => {
            let size_gb = u64::try_from(volume.size_gb).unwrap_or_default();
            rbd::map_device(&volume.pool, &volume.image_name, size_gb, volume.node_local).await?
        }
    };

    let label = format!("csfx-{}", volume.id.chars().take(11).collect::<String>());
    rbd::ensure_filesystem(&device, &label).await?;

    info!(volume_id = %volume.id, device = %device, adopted = adopted.is_some(), "Volume mapped");
    Ok(device)
}

#[cfg(test)]
mod tests {
    use super::super::fixtures::{json_client, local_state, reconciler, workload};
    use super::*;
    use crate::testing::FakeTools;

    #[tokio::test]
    async fn volumes_that_cannot_be_mapped_stay_unmounted() {
        let _tools = FakeTools::install(&[("systemctl", "exit 1"), ("rbd", "exit 1")]);
        let client = json_client(&[(
            "/api/agents/self/volumes",
            serde_json::json!([{
                "id": "v1", "pool": "p", "image_name": "i", "status": "in_use"
            }]),
        )])
        .await;
        let reconciler = reconciler(client, local_state());
        reconciler.process_volumes().await;
        assert!(reconciler.volumes.lock().await.is_empty());
        assert!(reconciler.volume_failures.lock().await.contains_key("v1"));

        reconciler
            .volumes
            .lock()
            .await
            .insert("old".to_string(), "/dev/missing".to_string());
        reconciler.release_unassigned_volumes(&[]).await;
        assert!(reconciler.volumes.lock().await.contains_key("old"));
    }

    #[test]
    fn only_managed_unassigned_images_are_orphaned() {
        let mapped = |image: &str| rbd::MappedImage {
            pool: "csfx".to_string(),
            image: image.to_string(),
            device: "/dev/rbd0".to_string(),
        };
        let assigned: Vec<client::AssignedVolume> = serde_json::from_value(serde_json::json!([{
            "id": "v1", "pool": "csfx", "image_name": "csfx-vol-a", "status": "in_use"
        }]))
        .unwrap();

        assert!(is_orphaned(&mapped("csfx-vol-b"), &assigned));
        assert!(!is_orphaned(&mapped("csfx-vol-a"), &assigned));
        assert!(!is_orphaned(&mapped("backup-of-an-admin"), &assigned));
    }

    #[tokio::test]
    async fn orphaned_mappings_are_checked_once_after_a_successful_listing() {
        let reconciler = reconciler(json_client(&[]).await, local_state());

        reconciler.release_orphaned_mappings(&[]).await;

        assert!(reconciler.mappings_checked.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn mapping_failures_become_the_workload_reason_and_fail_it_after_the_timeout() {
        let reconciler = reconciler(json_client(&[]).await, local_state());
        let mut waiting = workload("w1", "always", None);
        waiting.volume_mounts = serde_json::from_value(serde_json::json!([
            {"volume_id": "v1", "mount_path": "/data"}
        ]))
        .unwrap();

        assert_eq!(
            reconciler.volume_wait(&waiting).await,
            (Phase::Scheduled, WAITING_FOR_VOLUMES.to_string())
        );

        reconciler
            .record_volume_failure("v1", "rbd map failed: no such image".to_string())
            .await;
        let (phase, reason) = reconciler.volume_wait(&waiting).await;
        assert_eq!(phase, Phase::Scheduled);
        assert_eq!(
            reason,
            "Volume v1 could not be mapped: rbd map failed: no such image"
        );

        reconciler
            .volume_failures
            .lock()
            .await
            .get_mut("v1")
            .unwrap()
            .since -= VOLUME_MAP_TIMEOUT;
        assert_eq!(reconciler.volume_wait(&waiting).await.0, Phase::Failed);

        reconciler.release_unassigned_volumes(&[]).await;
        assert!(reconciler.volume_failures.lock().await.is_empty());
    }
}
