use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{header::CONTENT_TYPE, HeaderMap, StatusCode},
    response::Json,
    routing::{get, post},
    Router,
};
use chrono::{DateTime, Duration, Utc};
use entity::entities::workloads;
use sea_orm::EntityTrait;
use serde::Deserialize;
use uuid::Uuid;

use super::cluster::{error, internal, ApiError};
use crate::{
    auth::{agent::AgentApiKey, group_scope, rbac::CanViewWorkloads},
    rbac_service::ResourceGroupAccess,
    traces::{
        self,
        filter::{Scope, SpanFilter},
        latency::LatencyOverview,
        listing::{TraceDetail, TraceList, TraceQuery},
    },
    AppState,
};

pub const MAX_EXPORT_BYTES: usize = 4 * 1024 * 1024;
const PROTOBUF: &str = "application/x-protobuf";
const DEFAULT_WINDOW_HOURS: i64 = 24;
const MAX_WINDOW_DAYS: i64 = 30;
const DEFAULT_PAGE: u64 = 25;
const MAX_PAGE: u64 = 200;
const MAX_OFFSET: u64 = 100_000;
const TRACE_ID_HEX_CHARS: usize = 32;

#[derive(Debug, Default, Deserialize)]
pub struct TelemetryQuery {
    resource_group_id: Option<Uuid>,
    from: Option<DateTime<Utc>>,
    service: Option<String>,
    q: Option<String>,
    #[serde(default)]
    errors_only: bool,
    min_duration_ms: Option<f64>,
    limit: Option<u64>,
    offset: Option<u64>,
}

#[derive(Debug, Deserialize)]
pub struct IngestQuery {
    source_workload_id: Uuid,
}

pub async fn ingest_traces(
    agent: AgentApiKey,
    State(state): State<AppState>,
    Path(group_id): Path<Uuid>,
    Query(query): Query<IngestQuery>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<StatusCode, ApiError> {
    if headers
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        != Some(PROTOBUF)
    {
        return Err(error(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "trace exports must be otlp protobuf",
        ));
    }
    ensure_source(&state, &agent, group_id, query.source_workload_id).await?;
    let rows = traces::otlp::decode(&body, Utc::now().naive_utc()).map_err(|e| {
        tracing::debug!(error = %e, resource_group_id = %group_id, "rejected trace export");
        match e {
            traces::otlp::DecodeError::TooManySpans(_) => error(
                StatusCode::PAYLOAD_TOO_LARGE,
                "too many spans in one export",
            ),
            traces::otlp::DecodeError::Malformed(_) => {
                error(StatusCode::BAD_REQUEST, "malformed otlp trace export")
            }
        }
    })?;
    traces::store::insert(&state.db_conn, group_id, query.source_workload_id, &rows)
        .await
        .map_err(internal)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn ensure_source(
    state: &AppState,
    agent: &AgentApiKey,
    group_id: Uuid,
    workload_id: Uuid,
) -> Result<(), ApiError> {
    let workload = workloads::Entity::find_by_id(workload_id)
        .one(&state.db_conn)
        .await
        .map_err(internal)?;
    let hosted = workload.is_some_and(|workload| {
        workload.resource_group_id == Some(group_id)
            && workload.assigned_agent_id == Some(agent.agent_id)
    });
    if hosted {
        return Ok(());
    }
    tracing::warn!(resource_group_id = %group_id, source_workload_id = %workload_id, agent_id = %agent.agent_id, "rejected trace export for a workload the agent does not host");
    Err(error(
        StatusCode::FORBIDDEN,
        "workload is not hosted by this agent in that resource group",
    ))
}

async fn scope(
    state: &AppState,
    user_id: Uuid,
    requested: Option<Uuid>,
) -> Result<Scope, ApiError> {
    let access = group_scope::resource_group_access(state, user_id).await?;
    match (requested, access) {
        (Some(group), access) if access.allows(group) => Ok(Scope::Groups(vec![group])),
        (Some(_), _) => Err(error(
            StatusCode::FORBIDDEN,
            "this role has no access to that resource group",
        )),
        (None, ResourceGroupAccess::All) => Ok(Scope::All),
        (None, ResourceGroupAccess::Only(groups)) => {
            Ok(Scope::Groups(groups.iter().copied().collect()))
        }
    }
}

async fn span_filter(
    state: &AppState,
    user_id: Uuid,
    query: &TelemetryQuery,
) -> Result<SpanFilter, ApiError> {
    let now = Utc::now();
    let from = query
        .from
        .unwrap_or(now - Duration::hours(DEFAULT_WINDOW_HOURS))
        .max(now - Duration::days(MAX_WINDOW_DAYS));
    let scope = scope(state, user_id, query.resource_group_id).await?;
    Ok(SpanFilter::new(
        scope,
        from.naive_utc(),
        query.service.clone(),
        query.q.clone(),
    ))
}

pub async fn latency(
    CanViewWorkloads(claims): CanViewWorkloads,
    State(state): State<AppState>,
    Query(query): Query<TelemetryQuery>,
) -> Result<Json<LatencyOverview>, ApiError> {
    let filter = span_filter(&state, claims.user_id, &query).await?;
    traces::latency::overview(&state.db_conn, &filter, Utc::now().naive_utc())
        .await
        .map(Json)
        .map_err(internal)
}

pub async fn list_traces(
    CanViewWorkloads(claims): CanViewWorkloads,
    State(state): State<AppState>,
    Query(query): Query<TelemetryQuery>,
) -> Result<Json<TraceList>, ApiError> {
    let trace_query = TraceQuery {
        spans: span_filter(&state, claims.user_id, &query).await?,
        errors_only: query.errors_only,
        min_duration_ms: query
            .min_duration_ms
            .filter(|ms| ms.is_finite() && *ms > 0.0),
        limit: query.limit.unwrap_or(DEFAULT_PAGE).clamp(1, MAX_PAGE),
        offset: query.offset.unwrap_or(0).min(MAX_OFFSET),
    };
    traces::listing::list(&state.db_conn, &trace_query)
        .await
        .map(Json)
        .map_err(internal)
}

pub async fn get_trace(
    CanViewWorkloads(claims): CanViewWorkloads,
    State(state): State<AppState>,
    Path(trace_id): Path<String>,
    Query(query): Query<TelemetryQuery>,
) -> Result<Json<TraceDetail>, ApiError> {
    if !is_trace_id(&trace_id) {
        return Err(error(StatusCode::NOT_FOUND, "trace not found"));
    }
    let scope = scope(&state, claims.user_id, query.resource_group_id).await?;
    traces::listing::detail(&state.db_conn, &scope, &trace_id)
        .await
        .map_err(internal)?
        .map(Json)
        .ok_or_else(|| error(StatusCode::NOT_FOUND, "trace not found"))
}

fn is_trace_id(text: &str) -> bool {
    text.len() == TRACE_ID_HEX_CHARS && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub fn traces_routes() -> Router<AppState> {
    Router::new()
        .route("/telemetry/latency", get(latency))
        .route("/telemetry/traces", get(list_traces))
        .route("/telemetry/traces/{trace_id}", get(get_trace))
}

pub fn traces_agent_routes() -> Router<AppState> {
    Router::new().route(
        "/resource-groups/{id}/traces",
        post(ingest_traces).layer(DefaultBodyLimit::max(MAX_EXPORT_BYTES)),
    )
}

#[cfg(test)]
mod tests {
    use super::is_trace_id;

    #[test]
    fn trace_ids_are_32_hex_characters() {
        assert!(is_trace_id(&"0a".repeat(16)));
        assert!(is_trace_id(&"0A".repeat(16)));
        assert!(!is_trace_id(&"0a".repeat(15)));
        assert!(!is_trace_id(&format!("{}%", "0".repeat(31))));
    }
}
