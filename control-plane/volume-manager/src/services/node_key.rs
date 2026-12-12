use super::volume::VolumeService;
use crate::ceph::storage::{node_keys, pool_spec};
use crate::db::volumes as db;
use serde::Serialize;
use uuid::Uuid;

#[derive(Debug, Serialize)]
pub struct NodeKey {
    pub client_name: String,
    pub key: String,
}

impl VolumeService {
    pub async fn issue_node_key(&self, agent_id: Uuid) -> Result<Option<NodeKey>, String> {
        let Some(ceph) = &self.ceph else {
            return Ok(None);
        };
        let volumes = db::list_models(&self.db).await.map_err(|e| e.to_string())?;
        let default_pool = format!("{}/{}", db::DEFAULT_POOL, pool_spec::NAMESPACE);
        let pools = volumes
            .iter()
            .map(|volume| volume.pool.as_str())
            .chain([default_pool.as_str()]);
        let caps = node_keys::osd_caps(pools).map_err(|e| format!("{e:#}"))?;
        let key = node_keys::issue(&ceph.client, agent_id, &caps)
            .await
            .map_err(|e| format!("{e:#}"))?;
        Ok(Some(NodeKey {
            client_name: node_keys::client_name(agent_id),
            key,
        }))
    }

    pub async fn revoke_node_key(&self, agent_id: Uuid) -> Result<(), String> {
        let Some(ceph) = &self.ceph else {
            return Ok(());
        };
        node_keys::revoke(&ceph.client, agent_id)
            .await
            .map_err(|e| format!("{e:#}"))
    }
}
