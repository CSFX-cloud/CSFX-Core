use axum::{http::StatusCode, response::IntoResponse, routing::get, Router};
use sea_orm::DatabaseConnection;
use std::sync::Arc;

use crate::{
    handlers::{internal, stacks, workloads},
    services::scheduler::SchedulerService,
};
use axum::http::Method;
use shared::internal_auth::{
    RouteCallers, API_GATEWAY, FAILOVER_CONTROLLER, REGISTRY, SITE_BUILDER,
};

pub const CALLERS: &[RouteCallers] = &[
    (Method::POST, "/workloads", &[API_GATEWAY, SITE_BUILDER]),
    (Method::GET, "/workloads", &[API_GATEWAY, SITE_BUILDER]),
    (
        Method::DELETE,
        "/workloads/{id}",
        &[API_GATEWAY, SITE_BUILDER],
    ),
    (Method::PATCH, "/workloads/{id}", &[API_GATEWAY]),
    (Method::POST, "/workloads/{id}/stop", &[API_GATEWAY]),
    (Method::POST, "/workloads/{id}/restart", &[API_GATEWAY]),
    (Method::GET, "/workloads/{id}/events", &[API_GATEWAY]),
    (Method::POST, "/workload-stacks", &[API_GATEWAY]),
    (Method::GET, "/workload-stacks/{id}", &[API_GATEWAY]),
    (Method::DELETE, "/workload-stacks/{id}", &[API_GATEWAY]),
    (Method::PATCH, "/workload-stacks/{id}", &[API_GATEWAY]),
    (Method::POST, "/workload-stacks/{id}/stop", &[API_GATEWAY]),
    (
        Method::POST,
        "/workload-stacks/{id}/restart",
        &[API_GATEWAY],
    ),
    (Method::POST, "/internal/workloads/status", &[REGISTRY]),
    (Method::POST, "/internal/workloads/stats", &[API_GATEWAY]),
    (
        Method::POST,
        "/internal/workloads/{id}/restart-ack",
        &[API_GATEWAY],
    ),
    (
        Method::POST,
        "/internal/agents/{id}/reschedule",
        &[API_GATEWAY, FAILOVER_CONTROLLER],
    ),
    (
        Method::POST,
        "/internal/agents/{id}/release",
        &[FAILOVER_CONTROLLER],
    ),
];

#[derive(Clone)]
pub struct AppState {
    pub db: DatabaseConnection,
    pub scheduler: Arc<SchedulerService>,
}

pub async fn health_check() -> impl IntoResponse {
    (StatusCode::OK, "Scheduler Service OK")
}

pub fn create_router(state: AppState) -> Router {
    let router = Router::new()
        .route("/health", get(health_check))
        .route(
            "/workloads",
            axum::routing::post(workloads::create_workload),
        )
        .route("/workloads", get(workloads::list_workloads))
        .route(
            "/workloads/{id}",
            axum::routing::delete(workloads::delete_workload),
        )
        .route(
            "/workloads/{id}",
            axum::routing::patch(workloads::update_workload),
        )
        .route(
            "/workloads/{id}/stop",
            axum::routing::post(workloads::stop_workload),
        )
        .route(
            "/workloads/{id}/restart",
            axum::routing::post(workloads::restart_workload),
        )
        .route(
            "/workloads/{id}/events",
            get(workloads::list_workload_events),
        )
        .route(
            "/workload-stacks",
            axum::routing::post(stacks::create_stack),
        )
        .route(
            "/workload-stacks/{id}",
            axum::routing::get(stacks::get_stack),
        )
        .route(
            "/workload-stacks/{id}",
            axum::routing::delete(stacks::delete_stack),
        )
        .route(
            "/workload-stacks/{id}/stop",
            axum::routing::post(stacks::stop_stack),
        )
        .route(
            "/workload-stacks/{id}/restart",
            axum::routing::post(stacks::restart_stack),
        )
        .route(
            "/workload-stacks/{id}",
            axum::routing::patch(stacks::redeploy_stack),
        )
        .route(
            "/internal/workloads/status",
            axum::routing::post(internal::update_container_statuses),
        )
        .route(
            "/internal/workloads/stats",
            axum::routing::post(internal::update_workload_stats),
        )
        .route(
            "/internal/workloads/{id}/restart-ack",
            axum::routing::post(internal::ack_workload_restart),
        )
        .route(
            "/internal/agents/{id}/reschedule",
            axum::routing::post(internal::reschedule_agent_workloads),
        )
        .route(
            "/internal/agents/{id}/release",
            axum::routing::post(internal::release_agent_workloads),
        )
        .with_state(state);
    shared::observability::instrument(router)
}
