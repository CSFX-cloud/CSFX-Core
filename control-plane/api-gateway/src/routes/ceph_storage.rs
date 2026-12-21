use axum::{
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Json, Response},
    routing::{get, put},
    Router,
};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use shared::ceph_settings::{osd_file_max_bytes, set_osd_file_max_bytes};

use crate::auth::agent::AgentApiKey;
use crate::auth::rbac::{AuthenticatedUser, CanManageSystem};
use crate::service_client::Service;
use crate::AppState;

const GIB: u64 = 1 << 30;
const MIN_OSD_FILE_GIB: u64 = 10;

#[derive(Debug, Serialize, Deserialize)]
pub struct CephStorageSettings {
    pub osd_file_max_gb: Option<u64>,
}

async fn volume_manager(
    state: &AppState,
    method: Method,
    path: &str,
    body: Option<Value>,
) -> Response {
    match state
        .service_client
        .call_json(Service::VolumeManager, method, path, body)
        .await
    {
        Ok((status, Some(body))) if status.is_success() => (status, Json(body)).into_response(),
        Ok((status, None)) if status.is_success() => status.into_response(),
        Ok((status, _)) => {
            tracing::error!(path, status = %status, "volume manager refused ceph request");
            StatusCode::BAD_GATEWAY.into_response()
        }
        Err(e) => {
            tracing::error!(path, error = %e, "volume manager unreachable for ceph request");
            StatusCode::BAD_GATEWAY.into_response()
        }
    }
}

pub async fn report_self_storage(
    agent: AgentApiKey,
    State(state): State<AppState>,
    Json(report): Json<csfx_agent_api::ceph::StorageReport>,
) -> Response {
    let path = format!("/internal/agents/{}/storage", agent.agent_id);
    let body = serde_json::to_value(report).unwrap_or_default();
    volume_manager(&state, Method::PUT, &path, Some(body)).await
}

pub async fn get_self_ceph_plan(agent: AgentApiKey, State(state): State<AppState>) -> Response {
    let path = format!("/internal/agents/{}/ceph", agent.agent_id);
    volume_manager(&state, Method::GET, &path, None).await
}

pub async fn get_ceph_status(
    AuthenticatedUser(_claims): AuthenticatedUser,
    State(state): State<AppState>,
) -> Response {
    volume_manager(&state, Method::GET, "/internal/ceph/status", None).await
}

pub async fn get_ceph_settings(
    AuthenticatedUser(_claims): AuthenticatedUser,
    State(state): State<AppState>,
) -> Result<Json<CephStorageSettings>, StatusCode> {
    let bytes = osd_file_max_bytes(&state.db_conn).await.map_err(|e| {
        tracing::error!(error = %e, "ceph storage setting unreadable");
        StatusCode::INTERNAL_SERVER_ERROR
    })?;
    Ok(Json(CephStorageSettings {
        osd_file_max_gb: bytes.map(|bytes| bytes / GIB),
    }))
}

pub async fn update_ceph_settings(
    CanManageSystem(claims): CanManageSystem,
    State(state): State<AppState>,
    Json(request): Json<CephStorageSettings>,
) -> Response {
    if request
        .osd_file_max_gb
        .is_some_and(|gb| gb < MIN_OSD_FILE_GIB)
    {
        let error = format!("the osd file limit must be at least {MIN_OSD_FILE_GIB} GB");
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": error }))).into_response();
    }
    let bytes = request.osd_file_max_gb.map(|gb| gb.saturating_mul(GIB));
    if let Err(e) = set_osd_file_max_bytes(&state.db_conn, bytes).await {
        tracing::error!(error = %e, "ceph storage setting not saved");
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    tracing::info!(user = %claims.username, osd_file_max_gb = ?request.osd_file_max_gb, "ceph osd file limit changed");
    Json(request).into_response()
}

pub fn ceph_agent_routes() -> Router<AppState> {
    Router::new()
        .route("/agents/self/storage", put(report_self_storage))
        .route("/agents/self/ceph", get(get_self_ceph_plan))
}

pub fn ceph_storage_routes() -> Router<AppState> {
    Router::new()
        .route("/storage/ceph", get(get_ceph_status))
        .route(
            "/admin/settings/ceph",
            get(get_ceph_settings).put(update_ceph_settings),
        )
}
