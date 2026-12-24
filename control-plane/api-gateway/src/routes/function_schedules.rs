use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::Json,
    routing::{get, put},
    Router,
};
use chrono::{NaiveDateTime, Utc};
use entity::entities::function_schedules;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, EntityTrait, PaginatorTrait, QueryFilter, QueryOrder, Set,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::cluster::{error, internal, ApiError};
use super::function_jobs::seal_request;
use super::functions::{bad_request, load};
use crate::{
    auth::rbac::CanManageResourceGroups,
    functions::{request::FunctionRequest, schedules::next_run},
    AppState,
};

const MAX_EXPRESSION_LENGTH: usize = 128;
const MAX_SCHEDULES: u64 = 10;

#[derive(Debug, Deserialize)]
struct ScheduleRequest {
    expression: String,
    #[serde(default = "default_enabled")]
    enabled: bool,
    #[serde(flatten)]
    request: FunctionRequest,
}

fn default_enabled() -> bool {
    true
}

#[derive(Debug, Serialize)]
struct ScheduleResponse {
    id: Uuid,
    expression: String,
    enabled: bool,
    #[serde(flatten)]
    request: FunctionRequest,
    next_run_at: Option<String>,
    last_run_at: Option<String>,
}

fn describe(schedule: function_schedules::Model) -> Result<ScheduleResponse, ApiError> {
    let time = |time: NaiveDateTime| time.and_utc().to_rfc3339();
    Ok(ScheduleResponse {
        request: FunctionRequest::open(&schedule.request, schedule.function_id)
            .map_err(internal)?,
        id: schedule.id,
        expression: schedule.expression,
        next_run_at: schedule.enabled.then(|| time(schedule.next_run_at)),
        last_run_at: schedule.last_run_at.map(time),
        enabled: schedule.enabled,
    })
}

fn first_run(expression: &str) -> Result<NaiveDateTime, ApiError> {
    (expression.len() <= MAX_EXPRESSION_LENGTH)
        .then(|| next_run(expression, Utc::now().naive_utc()))
        .flatten()
        .ok_or_else(|| bad_request("expression must be a cron expression with five fields"))
}

async fn list_schedules(
    CanManageResourceGroups(_claims): CanManageResourceGroups,
    State(state): State<AppState>,
    Path((group_id, function_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<Vec<ScheduleResponse>>, ApiError> {
    load(&state, group_id, function_id).await?;
    function_schedules::Entity::find()
        .filter(function_schedules::Column::FunctionId.eq(function_id))
        .order_by_asc(function_schedules::Column::CreatedAt)
        .all(&state.db_conn)
        .await
        .map_err(internal)?
        .into_iter()
        .map(describe)
        .collect::<Result<Vec<_>, _>>()
        .map(Json)
}

async fn create_schedule(
    CanManageResourceGroups(claims): CanManageResourceGroups,
    State(state): State<AppState>,
    Path((group_id, function_id)): Path<(Uuid, Uuid)>,
    Json(request): Json<ScheduleRequest>,
) -> Result<(StatusCode, Json<ScheduleResponse>), ApiError> {
    load(&state, group_id, function_id).await?;
    let next_run_at = first_run(&request.expression)?;
    let sealed = seal_request(&request.request, function_id)?;
    let existing = function_schedules::Entity::find()
        .filter(function_schedules::Column::FunctionId.eq(function_id))
        .count(&state.db_conn)
        .await
        .map_err(internal)?;
    if existing >= MAX_SCHEDULES {
        return Err(error(
            StatusCode::CONFLICT,
            "a function can have at most 10 schedules",
        ));
    }
    let schedule = function_schedules::ActiveModel {
        id: Set(Uuid::new_v4()),
        function_id: Set(function_id),
        expression: Set(request.expression),
        request: Set(sealed),
        enabled: Set(request.enabled),
        next_run_at: Set(next_run_at),
        last_run_at: Set(None),
        created_at: Set(Utc::now().naive_utc()),
    }
    .insert(&state.db_conn)
    .await
    .map_err(internal)?;
    tracing::info!(user_id = %claims.user_id, function_id = %function_id, schedule_id = %schedule.id, "function schedule created");
    Ok((StatusCode::CREATED, Json(describe(schedule)?)))
}

async fn update_schedule(
    CanManageResourceGroups(claims): CanManageResourceGroups,
    State(state): State<AppState>,
    Path((group_id, function_id, schedule_id)): Path<(Uuid, Uuid, Uuid)>,
    Json(request): Json<ScheduleRequest>,
) -> Result<Json<ScheduleResponse>, ApiError> {
    load(&state, group_id, function_id).await?;
    let next_run_at = first_run(&request.expression)?;
    let sealed = seal_request(&request.request, function_id)?;
    let changes = function_schedules::ActiveModel {
        expression: Set(request.expression),
        request: Set(sealed),
        enabled: Set(request.enabled),
        next_run_at: Set(next_run_at),
        ..Default::default()
    };
    let updated = function_schedules::Entity::update_many()
        .set(changes)
        .filter(function_schedules::Column::Id.eq(schedule_id))
        .filter(function_schedules::Column::FunctionId.eq(function_id))
        .exec_with_returning(&state.db_conn)
        .await
        .map_err(internal)?
        .pop()
        .ok_or_else(not_found)?;
    tracing::info!(user_id = %claims.user_id, schedule_id = %schedule_id, "function schedule updated");
    describe(updated).map(Json)
}

fn not_found() -> ApiError {
    error(StatusCode::NOT_FOUND, "schedule not found")
}

async fn delete_schedule(
    CanManageResourceGroups(claims): CanManageResourceGroups,
    State(state): State<AppState>,
    Path((group_id, function_id, schedule_id)): Path<(Uuid, Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    load(&state, group_id, function_id).await?;
    let deleted = function_schedules::Entity::delete_many()
        .filter(function_schedules::Column::Id.eq(schedule_id))
        .filter(function_schedules::Column::FunctionId.eq(function_id))
        .exec(&state.db_conn)
        .await
        .map_err(internal)?;
    if deleted.rows_affected == 0 {
        return Err(not_found());
    }
    tracing::info!(user_id = %claims.user_id, schedule_id = %schedule_id, "function schedule deleted");
    Ok(StatusCode::NO_CONTENT)
}

pub(super) fn routes(function: &str) -> Router<AppState> {
    Router::new()
        .route(
            &format!("{function}/schedules"),
            get(list_schedules).post(create_schedule),
        )
        .route(
            &format!("{function}/schedules/{{schedule_id}}"),
            put(update_schedule).delete(delete_schedule),
        )
}
