use std::collections::HashMap;
use std::time::Instant;

use axum::{
    extract::{DefaultBodyLimit, Path, Query, State},
    http::StatusCode,
    response::Json,
    routing::{get, post},
    Router,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use chrono::{DateTime, Utc};
use csfx_agent_api::functions::{COLD_START_HEADER, MAX_PAYLOAD_BYTES};
use entity::entities::function_invocations;
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter, QueryOrder, QuerySelect};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use super::cluster::{error, internal, ApiError};
use super::functions::{bad_request, load};
use crate::{
    auth::rbac::{CanManageResourceGroups, CanViewResourceGroups},
    functions::{
        dispatch::{forwardable, log_of, Call, DispatchError},
        history::{self, Source},
        metrics::{self, Metrics},
        request::FunctionRequest,
    },
    AppState,
};

const DEFAULT_PAGE: u64 = 50;
const MAX_PAGE: u64 = 200;
const DEFAULT_HOURS: i64 = 24;
const MAX_HOURS: i64 = 168;

pub(super) fn parse_call(request: &FunctionRequest) -> Result<Call, ApiError> {
    request
        .call()
        .ok_or_else(|| bad_request("method, path or headers are invalid"))
}

#[derive(Debug, Serialize)]
struct InvokeResponse {
    request_id: Uuid,
    status: u16,
    headers: HashMap<String, String>,
    body: String,
    is_base64: bool,
    logs: String,
    cold_start: bool,
    duration_ms: u64,
}

async fn describe_reply(
    request_id: Uuid,
    started: Instant,
    reply: reqwest::Response,
) -> Result<InvokeResponse, ApiError> {
    let status = reply.status().as_u16();
    let logs = log_of(reply.headers());
    let cold_start = reply.headers().contains_key(COLD_START_HEADER);
    let headers = forwardable(reply.headers())
        .iter()
        .map(|(name, value)| {
            let value = String::from_utf8_lossy(value.as_bytes()).into_owned();
            (name.to_string(), value)
        })
        .collect();
    let bytes = reply.bytes().await.map_err(|failure| {
        tracing::warn!(request_id = %request_id, error = %failure, "function reply was cut off");
        error(StatusCode::BAD_GATEWAY, "the function reply was cut off")
    })?;
    let (body, is_base64) = match std::str::from_utf8(&bytes) {
        Ok(text) => (text.to_string(), false),
        Err(_) => (STANDARD.encode(&bytes), true),
    };
    Ok(InvokeResponse {
        request_id,
        status,
        headers,
        body,
        is_base64,
        logs,
        cold_start,
        duration_ms: started.elapsed().as_millis() as u64,
    })
}

fn describe_failure(request_id: Uuid, failure: DispatchError) -> ApiError {
    tracing::warn!(request_id = %request_id, error = ?failure, "function invocation failed");
    let body = json!({
        "error": failure.to_string(),
        "request_id": request_id,
        "logs": failure.log(),
    });
    (failure.status(), Json(body))
}

async fn invoke_function(
    CanManageResourceGroups(claims): CanManageResourceGroups,
    State(state): State<AppState>,
    Path((group_id, function_id)): Path<(Uuid, Uuid)>,
    Json(request): Json<FunctionRequest>,
) -> Result<Json<InvokeResponse>, ApiError> {
    let function = load(&state, group_id, function_id).await?;
    let call = parse_call(&request)?;
    let request_id = Uuid::new_v4();
    tracing::info!(user_id = %claims.user_id, function_id = %function_id, request_id = %request_id, "function invoked by user");
    let started = Instant::now();
    let reply = history::invoke(&state, &function, &call, request_id, Source::Test.into())
        .await
        .map_err(|failure| describe_failure(request_id, failure))?;
    describe_reply(request_id, started, reply).await.map(Json)
}

#[derive(Debug, Deserialize)]
struct InvocationQuery {
    before: Option<DateTime<Utc>>,
    limit: Option<u64>,
    #[serde(default)]
    failed: bool,
}

#[derive(Debug, Serialize)]
struct InvocationResponse {
    #[serde(flatten)]
    invocation: function_invocations::Model,
    started_at: String,
}

async fn list_invocations(
    CanViewResourceGroups(_claims): CanViewResourceGroups,
    State(state): State<AppState>,
    Path((group_id, function_id)): Path<(Uuid, Uuid)>,
    Query(query): Query<InvocationQuery>,
) -> Result<Json<Vec<InvocationResponse>>, ApiError> {
    load(&state, group_id, function_id).await?;
    let mut rows = function_invocations::Entity::find()
        .filter(function_invocations::Column::FunctionId.eq(function_id));
    if let Some(before) = query.before {
        rows = rows.filter(function_invocations::Column::CreatedAt.lt(before.naive_utc()));
    }
    if query.failed {
        rows = rows.filter(function_invocations::Column::StatusCode.gte(400));
    }
    let rows = rows
        .order_by_desc(function_invocations::Column::CreatedAt)
        .order_by_desc(function_invocations::Column::Id)
        .limit(query.limit.unwrap_or(DEFAULT_PAGE).clamp(1, MAX_PAGE))
        .all(&state.db_conn)
        .await
        .map_err(internal)?;
    Ok(Json(
        rows.into_iter()
            .map(|invocation| InvocationResponse {
                started_at: invocation.created_at.and_utc().to_rfc3339(),
                invocation,
            })
            .collect(),
    ))
}

#[derive(Debug, Deserialize)]
struct MetricsQuery {
    hours: Option<i64>,
}

async fn function_metrics(
    CanViewResourceGroups(_claims): CanViewResourceGroups,
    State(state): State<AppState>,
    Path((group_id, function_id)): Path<(Uuid, Uuid)>,
    Query(query): Query<MetricsQuery>,
) -> Result<Json<Metrics>, ApiError> {
    load(&state, group_id, function_id).await?;
    let hours = query.hours.unwrap_or(DEFAULT_HOURS).clamp(1, MAX_HOURS);
    metrics::load(&state.db_conn, function_id, hours)
        .await
        .map(Json)
        .map_err(internal)
}

pub(super) fn routes(function: &str) -> Router<AppState> {
    Router::new()
        .route(
            &format!("{function}/invoke"),
            post(invoke_function).layer(DefaultBodyLimit::max(MAX_PAYLOAD_BYTES)),
        )
        .route(&format!("{function}/invocations"), get(list_invocations))
        .route(&format!("{function}/metrics"), get(function_metrics))
}
