use axum::{http::StatusCode, response::IntoResponse, routing::get, Router};
use sea_orm::DatabaseConnection;
use std::sync::Arc;

use crate::{
    handlers::{cluster, internal, volumes},
    services::volume::VolumeService,
};
use axum::http::Method;
use shared::internal_auth::{RouteCallers, API_GATEWAY, FAILOVER_CONTROLLER, SCHEDULER};

pub const CALLERS: &[RouteCallers] = &[
    (Method::POST, "/volumes", &[API_GATEWAY, SCHEDULER]),
    (Method::GET, "/volumes", &[API_GATEWAY]),
    (Method::POST, "/volumes/import", &[API_GATEWAY]),
    (Method::GET, "/volumes/{id}/export", &[API_GATEWAY]),
    (Method::GET, "/volumes/{id}", &[API_GATEWAY]),
    (Method::DELETE, "/volumes/{id}", &[API_GATEWAY]),
    (Method::POST, "/volumes/{id}/attach", &[API_GATEWAY]),
    (Method::POST, "/volumes/{id}/resize", &[API_GATEWAY]),
    (Method::POST, "/volumes/{id}/detach", &[API_GATEWAY]),
    (Method::POST, "/volumes/{id}/snapshots", &[API_GATEWAY]),
    (Method::GET, "/volumes/{id}/snapshots", &[API_GATEWAY]),
    (
        Method::DELETE,
        "/volumes/{id}/snapshots/{snapshot_id}",
        &[API_GATEWAY],
    ),
    (
        Method::POST,
        "/internal/agents/{id}/detach-all",
        &[API_GATEWAY, FAILOVER_CONTROLLER],
    ),
    (
        Method::POST,
        "/internal/agents/{id}/ceph-key",
        &[API_GATEWAY],
    ),
    (
        Method::DELETE,
        "/internal/agents/{id}/ceph-key",
        &[API_GATEWAY],
    ),
    (Method::PUT, "/internal/agents/{id}/storage", &[API_GATEWAY]),
    (Method::GET, "/internal/agents/{id}/ceph", &[API_GATEWAY]),
    (Method::GET, "/internal/ceph/status", &[API_GATEWAY]),
];

#[derive(Clone)]
pub struct AppState {
    pub db: DatabaseConnection,
    pub volume_service: Arc<VolumeService>,
}

pub async fn health_check() -> impl IntoResponse {
    (StatusCode::OK, "Volume Manager OK")
}

pub fn create_router(state: AppState) -> Router {
    let router = Router::new()
        .route("/health", get(health_check))
        .route("/volumes", axum::routing::post(volumes::create_volume))
        .route("/volumes", get(volumes::list_volumes))
        .route(
            "/volumes/import",
            axum::routing::post(volumes::import_volume),
        )
        .route("/volumes/{id}/export", get(volumes::export_volume))
        .route("/volumes/{id}", get(volumes::get_volume))
        .route(
            "/volumes/{id}",
            axum::routing::delete(volumes::delete_volume),
        )
        .route(
            "/volumes/{id}/attach",
            axum::routing::post(volumes::attach_volume),
        )
        .route(
            "/volumes/{id}/resize",
            axum::routing::post(volumes::resize_volume),
        )
        .route(
            "/volumes/{id}/detach",
            axum::routing::post(volumes::detach_volume),
        )
        .route(
            "/volumes/{id}/snapshots",
            axum::routing::post(volumes::create_snapshot),
        )
        .route("/volumes/{id}/snapshots", get(volumes::list_snapshots))
        .route(
            "/volumes/{id}/snapshots/{snapshot_id}",
            axum::routing::delete(volumes::delete_snapshot),
        )
        .route(
            "/internal/agents/{id}/detach-all",
            axum::routing::post(internal::detach_all_for_agent),
        )
        .route(
            "/internal/agents/{id}/ceph-key",
            axum::routing::post(internal::issue_node_key).delete(internal::revoke_node_key),
        )
        .route(
            "/internal/agents/{id}/storage",
            axum::routing::put(cluster::record_storage),
        )
        .route("/internal/agents/{id}/ceph", get(cluster::node_plan))
        .route("/internal/ceph/status", get(cluster::cluster_status))
        .with_state(state);
    shared::observability::instrument(router)
}
