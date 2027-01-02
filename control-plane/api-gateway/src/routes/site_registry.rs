use axum::{
    extract::{Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post, put},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};

use super::app_proxy;
use crate::{
    auth::agent::AgentApiKey, registry_access::agent_may_pull, site_service::SiteError, AppState,
};

#[derive(Deserialize)]
struct PullTokenRequest {
    repository: String,
}

async fn issue_pull_token(
    agent: AgentApiKey,
    State(state): State<AppState>,
    Json(request): Json<PullTokenRequest>,
) -> Result<Json<Value>, SiteError> {
    if !agent_may_pull(&state.agent_db, agent.agent_id, &request.repository).await? {
        tracing::warn!(agent_id = %agent.agent_id, repository = %request.repository, "registry token refused, nothing on this agent uses the repository");
        return Err(SiteError::NotFound);
    }
    let builder = state.site_builder.as_ref().ok_or(SiteError::Unavailable)?;
    let body = json!({ "repository": request.repository });
    Ok(Json(
        builder
            .post("/internal/registries/pull-token", &body)
            .await?,
    ))
}

async fn forward_to_builder(State(state): State<AppState>, request: Request) -> Response {
    match &state.site_builder {
        Some(builder) => app_proxy::forward(builder.base_url(), request).await,
        None => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

pub fn site_registry_routes() -> Router<AppState> {
    Router::new()
        .route("/agents/self/registry-token", post(issue_pull_token))
        .route("/registry/token", get(forward_to_builder))
        .route("/callbacks/{id}/log", post(forward_to_builder))
        .route("/callbacks/{id}/artifact", put(forward_to_builder))
        .route("/callbacks/{id}/complete", post(forward_to_builder))
}
