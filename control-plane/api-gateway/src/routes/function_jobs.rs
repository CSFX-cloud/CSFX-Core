use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::Json,
    routing::{delete, get, post},
    Router,
};
use chrono::Utc;
use entity::entities::function_jobs;
use sea_orm::sea_query::Expr;
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter, QueryOrder, QuerySelect};
use serde::Serialize;
use serde_json::{json, Value};
use uuid::Uuid;

use super::cluster::{error, internal, ApiError};
use super::function_invocations::parse_call;
use super::functions::{bad_request, load};
use crate::{
    auth::rbac::{CanManageResourceGroups, CanViewResourceGroups},
    functions::{
        history::Source,
        jobs::{self, DEAD, QUEUED},
        request::FunctionRequest,
    },
    AppState,
};

const MAX_LISTED: u64 = 200;

#[derive(Debug, Serialize)]
struct JobResponse {
    id: Uuid,
    source: String,
    status: String,
    attempts: i32,
    due_at: String,
    last_error: Option<String>,
    created_at: String,
}

impl From<function_jobs::Model> for JobResponse {
    fn from(job: function_jobs::Model) -> Self {
        Self {
            id: job.id,
            source: job.source,
            status: job.status,
            attempts: job.attempts,
            due_at: job.due_at.and_utc().to_rfc3339(),
            last_error: job.last_error,
            created_at: job.created_at.and_utc().to_rfc3339(),
        }
    }
}

pub(super) fn seal_request(
    request: &FunctionRequest,
    function_id: Uuid,
) -> Result<Value, ApiError> {
    parse_call(request)?;
    if !request.is_storable() {
        return Err(bad_request("the stored request exceeds 256 KiB"));
    }
    request.seal(function_id).map_err(internal)
}

async fn list_jobs(
    CanViewResourceGroups(_claims): CanViewResourceGroups,
    State(state): State<AppState>,
    Path((group_id, function_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<Vec<JobResponse>>, ApiError> {
    load(&state, group_id, function_id).await?;
    let jobs = function_jobs::Entity::find()
        .filter(function_jobs::Column::FunctionId.eq(function_id))
        .order_by_desc(function_jobs::Column::CreatedAt)
        .limit(MAX_LISTED)
        .all(&state.db_conn)
        .await
        .map_err(internal)?;
    Ok(Json(jobs.into_iter().map(Into::into).collect()))
}

async fn create_job(
    CanManageResourceGroups(claims): CanManageResourceGroups,
    State(state): State<AppState>,
    Path((group_id, function_id)): Path<(Uuid, Uuid)>,
    Json(request): Json<FunctionRequest>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let function = load(&state, group_id, function_id).await?;
    if function.current_version_id.is_none() {
        return Err(error(
            StatusCode::NOT_FOUND,
            "the function has no deployed version",
        ));
    }
    let request = seal_request(&request, function_id)?;
    if jobs::is_queue_full(&state.db_conn, function_id)
        .await
        .map_err(internal)?
    {
        return Err(error(
            StatusCode::TOO_MANY_REQUESTS,
            "the function has too many pending jobs",
        ));
    }
    let id = jobs::enqueue(&state.db_conn, function_id, Source::Async, request)
        .await
        .map_err(internal)?;
    tracing::info!(user_id = %claims.user_id, function_id = %function_id, job_id = %id, "function job queued");
    Ok((StatusCode::ACCEPTED, Json(json!({ "job_id": id }))))
}

fn changed(rows: u64) -> Result<StatusCode, ApiError> {
    if rows == 0 {
        return Err(error(StatusCode::NOT_FOUND, "job not found or running"));
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn retry_job(
    CanManageResourceGroups(claims): CanManageResourceGroups,
    State(state): State<AppState>,
    Path((group_id, function_id, job_id)): Path<(Uuid, Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    load(&state, group_id, function_id).await?;
    let now = Utc::now().naive_utc();
    let updated = function_jobs::Entity::update_many()
        .col_expr(function_jobs::Column::Status, Expr::value(QUEUED))
        .col_expr(function_jobs::Column::Attempts, Expr::value(0))
        .col_expr(function_jobs::Column::DueAt, Expr::value(now))
        .col_expr(function_jobs::Column::CreatedAt, Expr::value(now))
        .filter(function_jobs::Column::Id.eq(job_id))
        .filter(function_jobs::Column::FunctionId.eq(function_id))
        .filter(function_jobs::Column::Status.eq(DEAD))
        .exec(&state.db_conn)
        .await
        .map_err(internal)?;
    tracing::info!(user_id = %claims.user_id, job_id = %job_id, "function job retried");
    changed(updated.rows_affected)
}

async fn delete_job(
    CanManageResourceGroups(claims): CanManageResourceGroups,
    State(state): State<AppState>,
    Path((group_id, function_id, job_id)): Path<(Uuid, Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    load(&state, group_id, function_id).await?;
    let deleted = function_jobs::Entity::delete_many()
        .filter(function_jobs::Column::Id.eq(job_id))
        .filter(function_jobs::Column::FunctionId.eq(function_id))
        .filter(function_jobs::Column::Status.is_in([DEAD, QUEUED]))
        .exec(&state.db_conn)
        .await
        .map_err(internal)?;
    tracing::info!(user_id = %claims.user_id, job_id = %job_id, "function job deleted");
    changed(deleted.rows_affected)
}

pub(super) fn routes(function: &str) -> Router<AppState> {
    let job = format!("{function}/jobs/{{job_id}}");
    Router::new()
        .route(&format!("{function}/jobs"), get(list_jobs).post(create_job))
        .route(&job, delete(delete_job))
        .route(&format!("{job}/retry"), post(retry_job))
}
