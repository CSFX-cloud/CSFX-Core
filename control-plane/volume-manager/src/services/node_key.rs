use super::volume::VolumeService;
use crate::ceph::storage::{node_keys, pool_spec};
use crate::db::volumes as db;
use entity::entities::volumes;
use serde::Serialize;
use uuid::Uuid;

fn node_pools(volumes: &[volumes::Model], agent_id: Uuid) -> Result<Option<String>, String> {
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
        .filter(|pool| node_keys::pool_list([*pool]).is_ok())
        .chain([default_pool.as_str()]);
    node_keys::pool_list(pools)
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
        if self.ceph().is_none() {
            return Ok(None);
        }
        let volumes = db::list_models(&self.db).await.map_err(|e| e.to_string())?;
        let Some(pools) = node_pools(&volumes, agent_id)? else {
            return Ok(None);
        };
        let key = node_keys::issue(agent_id, &pools)
            .await
            .map_err(|e| format!("{e:#}"))?;
        Ok(Some(NodeKey {
            client_name: node_keys::client_name(agent_id),
            key,
        }))
    }

    pub async fn revoke_node_key(&self, agent_id: Uuid) -> Result<(), String> {
        if self.ceph().is_none() {
            return Ok(());
        }
        node_keys::revoke(agent_id)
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
            managed_service_id: None,
            created_at: Default::default(),
            updated_at: None,
            site_id: String::new(),
            zone: String::new(),
            generation: 0,
            observed_generation: 0,
            node_local: false,
            home_agent_id: None,
        }
    }

    #[test]
    fn only_nodes_with_attached_volumes_get_pools() {
        let node = Uuid::new_v4();
        let volumes = [volume("fast/csfx", Some(node)), volume("a b", None)];
        assert_eq!(node_pools(&volumes, Uuid::new_v4()).unwrap(), None);
        assert_eq!(
            node_pools(&volumes, node).unwrap().unwrap(),
            "csfx-volumes/csfx,fast/csfx"
        );
    }
}
