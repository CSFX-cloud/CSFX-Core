use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{header::CONTENT_TYPE, HeaderMap, StatusCode},
    routing::post,
    Router,
};
use entity::entities::workloads;
use sea_orm::EntityTrait;
use serde::Deserialize;
use uuid::Uuid;

use super::cluster::{error, internal, ApiError};
use crate::{auth::agent::AgentApiKey, traces, AppState};

pub const MAX_EXPORT_BYTES: usize = 4 * 1024 * 1024;
const MAX_SPANS_PER_EXPORT: usize = 10_000;
const PROTOBUF: &str = "application/x-protobuf";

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
    let rows = traces::otlp::decode(&body).map_err(|e| {
        tracing::warn!(error = %e, resource_group_id = %group_id, "rejected malformed trace export");
        error(StatusCode::BAD_REQUEST, "malformed otlp trace export")
    })?;
    if rows.len() > MAX_SPANS_PER_EXPORT {
        return Err(error(
            StatusCode::PAYLOAD_TOO_LARGE,
            "too many spans in one export",
        ));
    }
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

pub fn traces_agent_routes() -> Router<AppState> {
    Router::new().route(
        "/resource-groups/{id}/traces",
        post(ingest_traces).layer(DefaultBodyLimit::max(MAX_EXPORT_BYTES)),
    )
}
