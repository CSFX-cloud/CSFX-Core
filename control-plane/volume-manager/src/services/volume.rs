use crate::log_info;
use entity::entities::volumes;
use sea_orm::DatabaseConnection;
use std::sync::Arc;
use uuid::Uuid;

use crate::ceph::storage::pool_spec;

use crate::ceph::ops::{CephManager, CephSlot};
use crate::ceph::storage::rbd::is_not_found;
use crate::ceph::storage::types::CephVolume;
use crate::db::volumes as db;
use crate::models::volume::{
    AttachVolumeRequest, CreateSnapshotRequest, CreateVolumeRequest, ResizeVolumeRequest,
    SnapshotResponse, VolumeResponse, VolumeStatus,
};

pub enum ServiceError {
    Conflict(String),
    Internal(String),
}

impl From<String> for ServiceError {
    fn from(message: String) -> Self {
        Self::Internal(message)
    }
}

fn delete_error(message: String) -> ServiceError {
    if message.contains("still has watchers") {
        return ServiceError::Conflict(
            "Volume is still mapped on a node, deletion continues once it is released".to_string(),
        );
    }
    ServiceError::Internal(message)
}

pub(crate) const IMAGE_FEATURES: [&str; 2] = ["layering", "exclusive-lock"];

pub(crate) fn place_in_namespace(req: &mut CreateVolumeRequest) -> Result<(), String> {
    let pool = req.pool.as_deref().unwrap_or(db::DEFAULT_POOL);
    req.pool = Some(pool_spec::namespaced(pool)?);
    Ok(())
}

pub struct VolumeService {
    pub(crate) db: DatabaseConnection,
    ceph: CephSlot,
}

impl VolumeService {
    pub fn new(db: DatabaseConnection, ceph: CephSlot) -> Self {
        Self { db, ceph }
    }

    pub fn ceph(&self) -> Option<Arc<CephManager>> {
        self.ceph.get()
    }

    pub(crate) fn attach_ceph(&self, manager: Arc<CephManager>) {
        self.ceph.set(manager);
    }

    pub(crate) fn ceph_for(&self, volume: &volumes::Model) -> Option<Arc<CephManager>> {
        if volume.node_local {
            return None;
        }
        self.ceph()
    }

    pub async fn create_volume(
        &self,
        mut req: CreateVolumeRequest,
    ) -> Result<VolumeResponse, String> {
        let ceph = self.ceph();
        if ceph.is_some() {
            place_in_namespace(&mut req)?;
        }
        let model = db::create(&self.db, &req, ceph.is_none())
            .await
            .map_err(|e| e.to_string())?;

        let Some(ceph) = ceph else {
            return self.mark(model.id, VolumeStatus::Available).await;
        };

        let volume = CephVolume {
            name: model.image_name.clone(),
            pool: model.pool.clone(),
            size_mb: (model.size_gb as u64) * 1024,
            features: IMAGE_FEATURES.iter().map(|f| f.to_string()).collect(),
        };

        if let Err(e) = ceph.rbd_manager.create_image(&volume).await {
            db::set_status(&self.db, model.id, VolumeStatus::Error)
                .await
                .map_err(|mark| format!("{:#}; marking error failed: {}", e, mark))?;
            return Err(format!("{:#}", e));
        }

        self.mark(model.id, VolumeStatus::Available).await
    }

    pub(crate) async fn mark(
        &self,
        id: Uuid,
        status: VolumeStatus,
    ) -> Result<VolumeResponse, String> {
        let model = db::set_status(&self.db, id, status)
            .await
            .map_err(|e| e.to_string())?;
        Ok(db::into_response(model))
    }

    pub async fn list_volumes(
        &self,
        after: Option<Uuid>,
        params: &shared::pagination::PageParams,
    ) -> Result<Vec<VolumeResponse>, String> {
        db::get_page(&self.db, after, params)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn get_volume(&self, id: Uuid) -> Result<Option<VolumeResponse>, String> {
        let model = db::get_by_id(&self.db, id)
            .await
            .map_err(|e| e.to_string())?;
        Ok(model.map(db::into_response))
    }

    pub async fn delete_volume(&self, id: Uuid) -> Result<(), ServiceError> {
        let model = db::get_by_id(&self.db, id)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("Volume {} not found", id))?;

        let claimed = db::begin_delete(&self.db, id)
            .await
            .map_err(|e| e.to_string())?;
        if !claimed {
            return Err(ServiceError::Conflict(format!(
                "Volume {} is attached or still being created and cannot be deleted",
                id
            )));
        }

        self.finish_delete(&model).await.map_err(delete_error)
    }

    pub async fn finish_delete(&self, model: &volumes::Model) -> Result<(), String> {
        if let Some(ceph) = self.ceph_for(model) {
            let rbd = &ceph.rbd_manager;
            let exists = rbd
                .image_exists(&model.pool, &model.image_name)
                .await
                .map_err(|e| format!("{:#}", e))?;
            if exists {
                rbd.purge_snapshots(&model.pool, &model.image_name)
                    .await
                    .map_err(|e| format!("{:#}", e))?;
                rbd.delete_image(&model.pool, &model.image_name)
                    .await
                    .map_err(|e| format!("{:#}", e))?;
            }
        }

        db::delete(&self.db, model.id)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn resize_volume(
        &self,
        volume_id: Uuid,
        req: ResizeVolumeRequest,
    ) -> Result<VolumeResponse, ServiceError> {
        let model = db::get_by_id(&self.db, volume_id)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("Volume {} not found", volume_id))?;

        if req.size_gb <= model.size_gb {
            return Err(ServiceError::Conflict(format!(
                "Volume {} can only grow beyond {} GB",
                volume_id, model.size_gb
            )));
        }

        if let Some(ceph) = self.ceph_for(&model) {
            ceph.rbd_manager
                .resize_image(&model.pool, &model.image_name, (req.size_gb as u64) * 1024)
                .await
                .map_err(|e| format!("{:#}", e))?;
        }

        let updated = db::resize(&self.db, model, req.size_gb)
            .await
            .map_err(|e| match e {
                sea_orm::DbErr::RecordNotUpdated => ServiceError::Conflict(format!(
                    "Volume {} was modified concurrently",
                    volume_id
                )),
                other => ServiceError::Internal(other.to_string()),
            })?;
        Ok(db::into_response(updated))
    }

    pub async fn attach_volume(
        &self,
        volume_id: Uuid,
        req: AttachVolumeRequest,
    ) -> Result<VolumeResponse, ServiceError> {
        db::get_by_id(&self.db, volume_id)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("Volume {} not found", volume_id))?;

        let updated = db::attach(&self.db, volume_id, req.agent_id, req.workload_id)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| {
                ServiceError::Conflict(format!(
                    "Volume {} is attached to another agent or not ready",
                    volume_id
                ))
            })?;

        Ok(db::into_response(updated))
    }

    pub async fn detach_volume(&self, volume_id: Uuid) -> Result<VolumeResponse, String> {
        db::get_by_id(&self.db, volume_id)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("Volume {} not found", volume_id))?;

        let updated = db::detach(&self.db, volume_id)
            .await
            .map_err(|e| e.to_string())?;

        Ok(db::into_response(updated))
    }

    pub async fn create_snapshot(
        &self,
        volume_id: Uuid,
        req: CreateSnapshotRequest,
    ) -> Result<SnapshotResponse, String> {
        let model = db::get_by_id(&self.db, volume_id)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("Volume {} not found", volume_id))?;

        if let Some(ceph) = self.ceph_for(&model) {
            ceph.rbd_manager
                .create_snapshot(&model.pool, &model.image_name, &req.name)
                .await
                .map_err(|e| format!("{:#}", e))?;
        }

        let snap = db::create_snapshot(&self.db, volume_id, &req.name)
            .await
            .map_err(|e| e.to_string())?;

        Ok(SnapshotResponse {
            id: snap.id,
            volume_id: snap.volume_id,
            name: snap.name,
            status: crate::models::volume::SnapshotStatus::Available,
            created_at: snap.created_at.and_utc(),
        })
    }

    pub async fn delete_snapshot(&self, volume_id: Uuid, snapshot_id: Uuid) -> Result<(), String> {
        let model = db::get_by_id(&self.db, volume_id)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("Volume {} not found", volume_id))?;
        let snapshot = db::get_snapshot(&self.db, volume_id, snapshot_id)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("Snapshot {} not found", snapshot_id))?;

        if let Some(ceph) = self.ceph_for(&model) {
            let removed = ceph
                .rbd_manager
                .delete_snapshot(&model.pool, &model.image_name, &snapshot.name)
                .await;
            if let Err(e) = removed {
                if !is_not_found(&e) {
                    return Err(format!("{:#}", e));
                }
            }
        }

        db::delete_snapshot(&self.db, snapshot_id)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn list_snapshots(&self, volume_id: Uuid) -> Result<Vec<SnapshotResponse>, String> {
        db::list_snapshots(&self.db, volume_id)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn force_detach_all(&self, agent_id: Uuid) -> Result<Vec<Uuid>, String> {
        let attached = db::get_attached_to_agent(&self.db, agent_id)
            .await
            .map_err(|e| e.to_string())?;

        let host_fenced = self.fence_lost_host(agent_id, &attached).await?;
        let mut detached_ids = Vec::with_capacity(attached.len());

        for volume in attached {
            if !host_fenced {
                self.fence_volume(&volume).await?;
            }

            db::detach(&self.db, volume.id)
                .await
                .map_err(|e| e.to_string())?;

            detached_ids.push(volume.id);
        }

        Ok(detached_ids)
    }

    async fn fence_volume(&self, volume: &volumes::Model) -> Result<(), String> {
        let Some(ceph) = self.ceph_for(volume) else {
            return Ok(());
        };

        let addresses = ceph
            .rbd_manager
            .watcher_addresses(&volume.pool, &volume.image_name)
            .await
            .map_err(|e| format!("{:#}", e))?;

        for address in addresses {
            ceph.client
                .blocklist_add(&address)
                .await
                .map_err(|e| format!("{:#}", e))?;
            log_info!(
                "volume_service",
                &format!(
                    "Fenced RBD client volume_id={} address={}",
                    volume.id, address
                )
            );
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watchers_on_the_image_are_a_conflict() {
        let busy = delete_error("rbd: error: image still has watchers".to_string());
        assert!(matches!(busy, ServiceError::Conflict(_)));
        let other = delete_error("pool missing".to_string());
        assert!(matches!(other, ServiceError::Internal(_)));
    }
}
