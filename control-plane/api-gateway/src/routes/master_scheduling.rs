use axum::{
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Json},
    routing::get,
    Router,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use shared::master_scheduling::{masters_schedulable, set_masters_schedulable};

use crate::{
    auth::rbac::{AuthenticatedUser, CanManageSystem},
    AppState,
};

const SETTINGS_PATH: &str = "/admin/settings/master-scheduling";

#[derive(Debug, Serialize, Deserialize)]
pub struct MasterSchedulingSettings {
    pub enabled: bool,
}

fn database_error(error: sea_orm::DbErr) -> (StatusCode, Json<serde_json::Value>) {
    tracing::error!(error = %error, "master scheduling setting failed");
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(json!({ "error": "database error" })),
    )
}

pub async fn get_master_scheduling(
    AuthenticatedUser(_claims): AuthenticatedUser,
    State(state): State<AppState>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    let enabled = masters_schedulable(&state.db_conn)
        .await
        .map_err(database_error)?;
    Ok(Json(MasterSchedulingSettings { enabled }))
}

pub async fn update_master_scheduling(
    CanManageSystem(claims): CanManageSystem,
    State(state): State<AppState>,
    Json(request): Json<MasterSchedulingSettings>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    set_masters_schedulable(&state.db_conn, request.enabled)
        .await
        .map_err(database_error)?;
    tracing::info!(user = %claims.username, enabled = request.enabled, "master scheduling changed");
    Ok(Json(request))
}

pub fn master_scheduling_routes() -> Router<AppState> {
    Router::new().route(
        SETTINGS_PATH,
        get(get_master_scheduling).put(update_master_scheduling),
    )
}
