use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use tokio::sync::Semaphore;
use uuid::Uuid;

use crate::server::AppState;

const MAX_PARALLEL_REVOCATIONS: usize = 8;

static REVOCATIONS: Semaphore = Semaphore::const_new(MAX_PARALLEL_REVOCATIONS);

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
    revoke_in_background(state, agent_id);
    Json(serde_json::json!({ "detached_volume_ids": volume_ids })).into_response()
}

fn revoke_in_background(state: AppState, agent_id: Uuid) {
    tokio::spawn(async move {
        let _permit = REVOCATIONS.acquire().await;
        if let Err(e) = state.volume_service.revoke_node_key(agent_id).await {
            crate::log_error!(
                "node_key",
                &format!("revocation failed agent={agent_id}: {e}")
            );
        }
    });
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
