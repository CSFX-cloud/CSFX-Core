use super::volume::VolumeService;
use crate::ceph::storage::{node_keys, pool_spec};
use crate::db::volumes as db;
use entity::entities::volumes;
use serde::Serialize;
use uuid::Uuid;

fn node_caps(volumes: &[volumes::Model], agent_id: Uuid) -> Result<Option<String>, String> {
    if !volumes
        .iter()
        .any(|volume| volume.attached_to_agent == Some(agent_id))
    {
        return Ok(None);
    }
    let default_pool = format!("{}/{}", db::DEFAULT_POOL, pool_spec::NAMESPACE);
    let pools = volumes
        .iter()
        .map(|volume| volume.pool.as_str())
        .filter(|pool| node_keys::osd_caps([*pool]).is_ok())
        .chain([default_pool.as_str()]);
    node_keys::osd_caps(pools)
        .map(Some)
        .map_err(|e| format!("{e:#}"))
}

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
        let Some(caps) = node_caps(&volumes, agent_id)? else {
            return Ok(None);
        };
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

#[cfg(test)]
mod tests {
    use super::*;

    fn volume(pool: &str, agent: Option<Uuid>) -> volumes::Model {
        volumes::Model {
            id: Uuid::new_v4(),
            name: "v".to_string(),
            size_gb: 1,
            pool: pool.to_string(),
            image_name: "v".to_string(),
            status: "in_use".to_string(),
            attached_to_agent: agent,
            attached_to_workload: None,
            mapped_device: None,
            organization_id: None,
            resource_group_id: None,
            created_at: Default::default(),
            updated_at: None,
            site_id: String::new(),
            zone: String::new(),
            generation: 0,
            observed_generation: 0,
        }
    }

    #[test]
    fn only_nodes_with_attached_volumes_get_capabilities() {
        let node = Uuid::new_v4();
        let volumes = [volume("fast/csfx", Some(node)), volume("a b", None)];
        assert_eq!(node_caps(&volumes, Uuid::new_v4()).unwrap(), None);
        assert_eq!(
            node_caps(&volumes, node).unwrap().unwrap(),
            "profile rbd pool=csfx-volumes namespace=csfx, profile rbd pool=fast namespace=csfx"
        );
    }
}
