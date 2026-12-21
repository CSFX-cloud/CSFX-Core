use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use csfx_agent_api::ceph::StorageReport;
use uuid::Uuid;

use crate::cluster::{helper, plan, store};
use crate::server::AppState;

fn failed(error: impl std::fmt::Display) -> Response {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(serde_json::json!({ "error": error.to_string() })),
    )
        .into_response()
}

pub async fn record_storage(
    State(state): State<AppState>,
    Path(agent_id): Path<Uuid>,
    Json(report): Json<StorageReport>,
) -> Response {
    match store::record_report(&state.db, agent_id, &report).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => failed(e),
    }
}

pub async fn node_plan(State(state): State<AppState>, Path(agent_id): Path<Uuid>) -> Response {
    let loaded = async {
        Ok::<_, sea_orm::DbErr>((
            store::cluster(&state.db).await?,
            store::nodes(&state.db).await?,
            store::tunnel_ips(&state.db).await?,
        ))
    };
    match loaded.await {
        Ok((cluster, nodes, ips)) => match plan::node_plan(&cluster, &nodes, &ips, agent_id) {
            Some(plan) => Json(plan).into_response(),
            None => StatusCode::NO_CONTENT.into_response(),
        },
        Err(e) => failed(e),
    }
}

pub async fn cluster_status(State(state): State<AppState>) -> Response {
    let cluster = match store::cluster(&state.db).await {
        Ok(cluster) => cluster,
        Err(e) => return failed(e),
    };
    let nodes = match store::nodes(&state.db).await {
        Ok(nodes) => nodes,
        Err(e) => return failed(e),
    };
    let health = match cluster.phase.as_str() {
        store::PHASE_INACTIVE => None,
        _ => helper::status().await.ok(),
    };
    let osd_file_max_bytes = shared::ceph_settings::osd_file_max_bytes(&state.db)
        .await
        .unwrap_or_default();
    Json(serde_json::json!({
        "phase": cluster.phase,
        "fsid": cluster.fsid,
        "status": health,
        "osd_file_max_bytes": osd_file_max_bytes,
        "nodes": nodes,
    }))
    .into_response()
}
