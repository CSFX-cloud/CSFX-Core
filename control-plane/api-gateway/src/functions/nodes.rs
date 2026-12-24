use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use entity::entities::agents;
use sea_orm::{ColumnTrait, DatabaseConnection, DbErr, EntityTrait, QueryFilter};
use shared::master_scheduling::masters_schedulable;
use uuid::Uuid;

use crate::{routes::agent_proxy::agent_address, ttl_cache::TtlCache};

const CACHE_TTL: Duration = Duration::from_secs(5);
const CACHE_KEY: &str = "nodes";
const ROLE_MASTER: &str = "master";

static NODES: LazyLock<TtlCache<Arc<Vec<Node>>>> = LazyLock::new(|| TtlCache::new(CACHE_TTL));

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    pub id: Uuid,
    pub address: String,
}

async fn load(db: &DatabaseConnection) -> Result<Vec<Node>, DbErr> {
    let mut query = agents::Entity::find()
        .filter(agents::Column::Status.eq("Online"))
        .filter(agents::Column::Cordoned.eq(false))
        .filter(agents::Column::KvmCapable.eq(true));
    if !masters_schedulable(db).await? {
        query = query.filter(agents::Column::Role.ne(ROLE_MASTER));
    }
    Ok(query
        .all(db)
        .await?
        .into_iter()
        .filter_map(|agent| {
            Some(Node {
                id: agent.id,
                address: agent_address(agent)?,
            })
        })
        .collect())
}

pub async fn preferred(
    db: &DatabaseConnection,
    function_id: Uuid,
    count: usize,
) -> Result<Vec<Node>, DbErr> {
    let nodes = match NODES.get(CACHE_KEY) {
        Some(nodes) => nodes,
        None => {
            let loaded = Arc::new(load(db).await?);
            NODES.insert(CACHE_KEY, loaded.clone());
            loaded
        }
    };
    Ok(ranked(&nodes, function_id, count))
}

fn ranked(nodes: &[Node], function_id: Uuid, count: usize) -> Vec<Node> {
    let mut scored: Vec<(u64, &Node)> = nodes
        .iter()
        .map(|node| (score(function_id, node.id), node))
        .collect();
    scored.sort_unstable_by_key(|(score, node)| (*score, node.id));
    scored
        .into_iter()
        .take(count)
        .map(|(_, node)| node.clone())
        .collect()
}

fn score(function_id: Uuid, node_id: Uuid) -> u64 {
    let mut hasher = DefaultHasher::new();
    (function_id, node_id).hash(&mut hasher);
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn nodes(count: u128) -> Vec<Node> {
        (0..count)
            .map(|index| Node {
                id: Uuid::from_u128(index),
                address: index.to_string(),
            })
            .collect()
    }

    #[test]
    fn a_function_keeps_its_node_when_others_leave() {
        let function = Uuid::from_u128(7);
        let nodes = nodes(20);
        let first = ranked(&nodes, function, 3);
        let remaining: Vec<Node> = nodes
            .iter()
            .filter(|node| node.id != first[1].id)
            .cloned()
            .collect();
        let after = ranked(&remaining, function, 2);
        assert_eq!(after, [first[0].clone(), first[2].clone()]);
    }

    #[test]
    fn functions_spread_over_the_nodes() {
        let nodes = nodes(10);
        let used: HashSet<Uuid> = (0..200)
            .map(|index| ranked(&nodes, Uuid::from_u128(index), 1)[0].id)
            .collect();
        assert_eq!(used.len(), 10);
    }
}
