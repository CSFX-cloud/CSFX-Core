use axum::{extract::State, response::Json, routing::get, Router};
use serde::{Deserialize, Serialize};

use crate::{
    auth::rbac::{CanManageSystem, CanViewSecrets},
    routes::vaults::ApiResult,
    vault_rules, AppState,
};

#[derive(Serialize, Deserialize)]
pub struct VaultSettings {
    secret_name_pattern: Option<String>,
}

async fn current(state: &AppState) -> ApiResult<Json<VaultSettings>> {
    let secret_name_pattern = vault_rules::load_pattern(&state.db_conn).await?;
    Ok(Json(VaultSettings {
        secret_name_pattern,
    }))
}

pub async fn get_settings(
    CanViewSecrets(_claims): CanViewSecrets,
    State(state): State<AppState>,
) -> ApiResult<Json<VaultSettings>> {
    current(&state).await
}

pub async fn update_settings(
    CanManageSystem(_claims): CanManageSystem,
    State(state): State<AppState>,
    Json(request): Json<VaultSettings>,
) -> ApiResult<Json<VaultSettings>> {
    vault_rules::save_pattern(&state.db_conn, request.secret_name_pattern.as_deref()).await?;
    current(&state).await
}

pub fn vault_settings_routes() -> Router<AppState> {
    Router::new().route(
        "/admin/settings/vault",
        get(get_settings).put(update_settings),
    )
}
