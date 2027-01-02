use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::Json,
    Extension,
};
use serde::{Deserialize, Serialize};
use shared::internal_auth::Caller;
use shared::validate::is_dns_label;
use uuid::Uuid;

use crate::{
    handlers::{api_error, ApiError},
    models::agent::{PreRegisterRequest, PreRegisterResponse},
    server::AppState,
    services::bootstrap_tokens::{is_valid_role, ROLE_WORKER},
};

#[derive(Debug, Deserialize)]
pub struct CreateBootstrapTokenRequest {
    pub description: Option<String>,
    pub ttl_hours: Option<i64>,
    pub max_uses: Option<i32>,
    pub role: Option<String>,
    pub zone: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct RevokeBootstrapTokenResponse {
    pub message: String,
}

pub async fn pre_register_agent(
    State(state): State<AppState>,
    Extension(Caller(caller)): Extension<Caller>,
    Json(request): Json<PreRegisterRequest>,
) -> Result<Json<PreRegisterResponse>, ApiError> {
    let ttl_hours = request.ttl_hours.unwrap_or(24);
    let agent_id = Uuid::new_v4();

    let token = state
        .token_manager
        .create_token(
            agent_id,
            request.name.clone(),
            request.hostname.clone(),
            Some(format!(
                "Pre-registration for {}@{}",
                request.name, request.hostname
            )),
            caller,
            ttl_hours,
        )
        .await;

    Ok(Json(PreRegisterResponse {
        agent_id,
        registration_token: token.token,
        token_expires_at: token.expires_at.to_rfc3339(),
        message: format!(
            "Agent '{}@{}' pre-registered. Use the registration token for initial connection.",
            request.name, request.hostname
        ),
    }))
}

pub async fn list_pending_agents(
    State(state): State<AppState>,
) -> Json<Vec<crate::models::agent::PreRegisteredAgent>> {
    Json(state.agent_registry.list_pending_agents().await)
}

pub async fn delete_pending_agent(
    State(state): State<AppState>,
    Path(agent_id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    match state
        .agent_registry
        .delete_pre_registered_agent(agent_id)
        .await
    {
        Ok(_) => Ok(StatusCode::NO_CONTENT),
        Err(e) => Err(api_error(StatusCode::NOT_FOUND, e)),
    }
}

pub async fn list_tokens(
    State(state): State<AppState>,
) -> Json<Vec<crate::services::tokens::RegistrationToken>> {
    Json(state.token_manager.list_tokens().await)
}

pub async fn list_agents(
    State(state): State<AppState>,
) -> Json<Vec<crate::models::agent::RegisteredAgent>> {
    Json(state.agent_registry.list_agents().await)
}

pub async fn get_agent(
    State(state): State<AppState>,
    Path(agent_id): Path<Uuid>,
) -> Result<Json<crate::models::agent::RegisteredAgent>, StatusCode> {
    match state.agent_registry.get_agent(agent_id).await {
        Some(agent) => Ok(Json(agent)),
        None => Err(StatusCode::NOT_FOUND),
    }
}

fn internal_error(message: String) -> ApiError {
    api_error(StatusCode::INTERNAL_SERVER_ERROR, message)
}

pub async fn deregister_agent(
    State(state): State<AppState>,
    Path(agent_id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    state
        .api_key_manager
        .revoke_key(agent_id)
        .await
        .map_err(internal_error)?;
    state
        .pki_service
        .revoke_active_certificate(agent_id, "deregistered".to_string())
        .await
        .map_err(|e| internal_error(e.to_string()))?;

    match state
        .agent_registry
        .deregister_agent(agent_id, &state.mgmt_ipam)
        .await
    {
        Ok(_) => Ok(StatusCode::NO_CONTENT),
        Err(e) => Err(api_error(
            StatusCode::NOT_FOUND,
            format!("Failed to deregister agent: {}", e),
        )),
    }
}

pub async fn get_statistics(
    State(state): State<AppState>,
) -> Json<crate::models::agent::AgentStatistics> {
    Json(state.agent_registry.get_statistics().await)
}

pub async fn create_bootstrap_token(
    State(state): State<AppState>,
    Extension(Caller(caller)): Extension<Caller>,
    Json(request): Json<CreateBootstrapTokenRequest>,
) -> Result<Json<crate::services::bootstrap_tokens::BootstrapToken>, ApiError> {
    let ttl_hours = request.ttl_hours.unwrap_or(24 * 30);
    let max_uses = request.max_uses.unwrap_or(100);
    let role = request.role.unwrap_or_else(|| ROLE_WORKER.to_string());
    if !is_valid_role(&role) {
        return Err(api_error(
            StatusCode::BAD_REQUEST,
            format!("Invalid role '{}', expected master or worker", role),
        ));
    }
    if request
        .zone
        .as_deref()
        .is_some_and(|zone| !is_dns_label(zone, false))
    {
        return Err(api_error(
            StatusCode::BAD_REQUEST,
            "zone must be a lowercase dns label",
        ));
    }

    state
        .bootstrap_token_manager
        .create(
            request.description,
            caller,
            ttl_hours,
            max_uses,
            role,
            request.zone,
        )
        .await
        .map(Json)
        .map_err(|e| api_error(StatusCode::INTERNAL_SERVER_ERROR, e))
}

pub async fn list_bootstrap_tokens(
    State(state): State<AppState>,
) -> Json<Vec<crate::services::bootstrap_tokens::BootstrapToken>> {
    Json(state.bootstrap_token_manager.list().await)
}

pub async fn revoke_bootstrap_token(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<RevokeBootstrapTokenResponse>, ApiError> {
    state
        .bootstrap_token_manager
        .revoke(id)
        .await
        .map(|_| {
            Json(RevokeBootstrapTokenResponse {
                message: format!("Bootstrap token {} revoked", id),
            })
        })
        .map_err(|e| api_error(StatusCode::NOT_FOUND, e))
}
