use entity::entities::{function_versions, functions, workloads};
use sea_orm::{ColumnTrait, DatabaseConnection, DbErr, EntityTrait, QueryFilter, QuerySelect};
use shared::images::site_registry_repository;
use std::collections::BTreeSet;
use uuid::Uuid;

use crate::functions::{dispatch::MAX_NODES_TRIED, nodes};

async fn runs_workload(
    db: &DatabaseConnection,
    agent_id: Uuid,
    repository: &str,
) -> Result<bool, DbErr> {
    let images: Vec<(String, Option<Uuid>)> = workloads::Entity::find()
        .filter(workloads::Column::AssignedAgentId.eq(agent_id))
        .filter(workloads::Column::DesiredState.ne("stopped"))
        .filter(workloads::Column::Image.contains(repository))
        .select_only()
        .column(workloads::Column::Image)
        .column(workloads::Column::ResourceGroupId)
        .into_tuple()
        .all(db)
        .await?;
    Ok(images
        .iter()
        .any(|(image, group_id)| site_registry_repository(image, *group_id) == Some(repository)))
}

async fn runs_function(
    db: &DatabaseConnection,
    agent_id: Uuid,
    repository: &str,
) -> Result<bool, DbErr> {
    let versions: Vec<(String, Uuid, Uuid)> = function_versions::Entity::find()
        .inner_join(functions::Entity)
        .filter(function_versions::Column::Image.contains(repository))
        .select_only()
        .column(function_versions::Column::Image)
        .column(functions::Column::Id)
        .column(functions::Column::ResourceGroupId)
        .into_tuple()
        .all(db)
        .await?;
    let candidates: BTreeSet<Uuid> = versions
        .iter()
        .filter(|(image, _, group_id)| {
            site_registry_repository(image, Some(*group_id)) == Some(repository)
        })
        .map(|(_, function_id, _)| *function_id)
        .collect();
    for function_id in candidates {
        let nodes = nodes::preferred(db, function_id, MAX_NODES_TRIED).await?;
        if nodes.iter().any(|node| node.id == agent_id) {
            return Ok(true);
        }
    }
    Ok(false)
}

pub async fn agent_may_pull(
    db: &DatabaseConnection,
    agent_id: Uuid,
    repository: &str,
) -> Result<bool, DbErr> {
    Ok(runs_workload(db, agent_id, repository).await?
        || runs_function(db, agent_id, repository).await?)
}
