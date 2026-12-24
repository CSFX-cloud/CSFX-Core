use std::collections::HashMap;

use entity::entities::functions;
use sea_orm::sea_query::Expr;
use sea_orm::{ColumnTrait, DbErr, EntityTrait, QueryFilter};
use serde_json::Value;
use shared::env_secrets;
use uuid::Uuid;

use crate::{
    secret_rotation::{current_versions, decide, Rotation},
    site_service::SiteError,
    workload_secrets::refs_in_env,
    AppState,
};

pub async fn check_all(state: &AppState, seen: &mut HashMap<String, u64>) -> Result<(), DbErr> {
    let deployed = functions::Entity::find()
        .filter(functions::Column::CurrentVersionId.is_not_null())
        .all(&state.db_conn)
        .await?;
    for function in deployed {
        if let Err(error) = check(state, &function, seen).await {
            tracing::warn!(function_id = %function.id, error = %error, "secret rotation check skipped");
        }
    }
    Ok(())
}

async fn check(
    state: &AppState,
    function: &functions::Model,
    seen: &mut HashMap<String, u64>,
) -> Result<(), SiteError> {
    let env = env_secrets::open(&function.env_vars, &env_secrets::function_env(function.id))
        .map_err(|error| SiteError::Database(DbErr::Custom(error.to_string())))?;
    let references = refs_in_env(&env);
    if references.is_empty() {
        return Ok(());
    }
    let current = current_versions(state, function.resource_group_id, &references, seen).await?;
    match decide(function.secret_versions.as_ref(), &current) {
        Rotation::Unchanged => Ok(()),
        Rotation::Record => store(state, function, current, function.revision_id).await,
        Rotation::Restart => {
            store(state, function, current, Uuid::new_v4()).await?;
            tracing::info!(function_id = %function.id, "function renewed after secret rotation");
            Ok(())
        }
    }
}

async fn store(
    state: &AppState,
    function: &functions::Model,
    versions: Value,
    revision_id: Uuid,
) -> Result<(), SiteError> {
    functions::Entity::update_many()
        .col_expr(functions::Column::SecretVersions, Expr::value(versions))
        .col_expr(functions::Column::RevisionId, Expr::value(revision_id))
        .filter(functions::Column::Id.eq(function.id))
        .filter(functions::Column::RevisionId.eq(function.revision_id))
        .exec(&state.db_conn)
        .await?;
    Ok(())
}
