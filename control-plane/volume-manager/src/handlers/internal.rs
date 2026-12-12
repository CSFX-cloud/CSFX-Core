use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use uuid::Uuid;

use crate::server::AppState;

fn failed(error: String) -> Response {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(serde_json::json!({ "error": error })),
    )
        .into_response()
}

pub async fn detach_all_for_agent(
    State(state): State<AppState>,
    Path(agent_id): Path<Uuid>,
) -> Response {
    let volume_ids = match state.volume_service.force_detach_all(agent_id).await {
        Ok(volume_ids) => volume_ids,
        Err(e) => return failed(e),
    };
    if let Err(e) = state.volume_service.revoke_node_key(agent_id).await {
        return failed(e);
    }
    Json(serde_json::json!({ "detached_volume_ids": volume_ids })).into_response()
}

pub async fn issue_node_key(State(state): State<AppState>, Path(agent_id): Path<Uuid>) -> Response {
    match state.volume_service.issue_node_key(agent_id).await {
        Ok(Some(key)) => Json(key).into_response(),
        Ok(None) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => failed(e),
    }
}

pub async fn revoke_node_key(
    State(state): State<AppState>,
    Path(agent_id): Path<Uuid>,
) -> Response {
    match state.volume_service.revoke_node_key(agent_id).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => failed(e),
    }
}
