use axum::{
    extract::{Path, State},
    response::Json,
    routing::get,
    Router,
};
use entity::entities::function_quotas;
use sea_orm::sea_query::OnConflict;
use sea_orm::{EntityTrait, Set};
use serde::Serialize;
use uuid::Uuid;

use super::cluster::{internal, ApiError};
use super::functions::bad_request;
use super::ingress::ensure_group;
use crate::{
    auth::rbac::{CanManageSystem, CanViewResourceGroups},
    functions::quota::{self, Limits, Usage},
    AppState,
};

const MAX_FUNCTIONS: i32 = 10_000;
const MAX_MEMORY_MIB: i64 = 1 << 30;

#[derive(Debug, Serialize)]
struct QuotaResponse {
    #[serde(flatten)]
    limits: Limits,
    used: Usage,
}

async fn describe(state: &AppState, group_id: Uuid) -> Result<Json<QuotaResponse>, ApiError> {
    Ok(Json(QuotaResponse {
        limits: quota::limits(&state.db_conn, group_id)
            .await
            .map_err(internal)?,
        used: quota::usage(&state.db_conn, group_id)
            .await
            .map_err(internal)?,
    }))
}

async fn get_quota(
    CanViewResourceGroups(_claims): CanViewResourceGroups,
    State(state): State<AppState>,
    Path(group_id): Path<Uuid>,
) -> Result<Json<QuotaResponse>, ApiError> {
    ensure_group(&state, group_id).await?;
    describe(&state, group_id).await
}

async fn set_quota(
    CanManageSystem(claims): CanManageSystem,
    State(state): State<AppState>,
    Path(group_id): Path<Uuid>,
    Json(limits): Json<Limits>,
) -> Result<Json<QuotaResponse>, ApiError> {
    ensure_group(&state, group_id).await?;
    if !(0..=MAX_FUNCTIONS).contains(&limits.max_functions)
        || !(0..=MAX_MEMORY_MIB).contains(&limits.max_memory_mib)
    {
        return Err(bad_request("the quota is out of range"));
    }
    function_quotas::Entity::insert(function_quotas::ActiveModel {
        resource_group_id: Set(group_id),
        max_functions: Set(limits.max_functions),
        max_memory_mib: Set(limits.max_memory_mib),
    })
    .on_conflict(
        OnConflict::column(function_quotas::Column::ResourceGroupId)
            .update_columns([
                function_quotas::Column::MaxFunctions,
                function_quotas::Column::MaxMemoryMib,
            ])
            .to_owned(),
    )
    .exec_without_returning(&state.db_conn)
    .await
    .map_err(internal)?;
    tracing::info!(user_id = %claims.user_id, resource_group_id = %group_id, max_functions = limits.max_functions, max_memory_mib = limits.max_memory_mib, "function quota changed");
    describe(&state, group_id).await
}

pub(super) fn routes() -> Router<AppState> {
    Router::new().route(
        "/resource-groups/{group_id}/function-quota",
        get(get_quota).put(set_quota),
    )
}
