use axum::{
    http::StatusCode,
    response::IntoResponse,
    routing::{delete, get, post},
    Router,
};
use sea_orm::DatabaseConnection;

use crate::handlers::events;
use axum::http::Method;
use shared::internal_auth::{RouteCallers, API_GATEWAY};

pub const CALLERS: &[RouteCallers] = &[
    (Method::GET, "/events", &[API_GATEWAY]),
    (Method::POST, "/events/resolve", &[API_GATEWAY]),
    (Method::POST, "/events/{event_id}/resolve", &[API_GATEWAY]),
    (
        Method::POST,
        "/agents/{agent_id}/maintenance",
        &[API_GATEWAY],
    ),
    (
        Method::DELETE,
        "/agents/{agent_id}/maintenance",
        &[API_GATEWAY],
    ),
];

#[derive(Clone)]
pub struct AppState {
    pub db: DatabaseConnection,
}

pub async fn health_check() -> impl IntoResponse {
    (StatusCode::OK, "Failover Controller OK")
}

pub fn create_router(state: AppState) -> Router {
    let router = Router::new()
        .route("/health", get(health_check))
        .route("/events", get(events::list_events))
        .route("/events/resolve", post(events::resolve_events))
        .route("/events/{event_id}/resolve", post(events::resolve_event))
        .route(
            "/agents/{agent_id}/maintenance",
            post(events::set_maintenance),
        )
        .route(
            "/agents/{agent_id}/maintenance",
            delete(events::clear_maintenance),
        )
        .with_state(state);
    shared::observability::instrument(router)
}
