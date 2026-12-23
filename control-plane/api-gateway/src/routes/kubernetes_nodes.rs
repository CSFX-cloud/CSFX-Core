use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::Json,
    routing::{get, post},
    Router,
};
use entity::{
    entities::{managed_services, workloads},
    Workloads,
};
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter, QueryOrder};
use serde_json::{json, Value};
use uuid::Uuid;

use super::agent_proxy::{agent_call, agent_url, fetch_proxy_ticket, resolve_agent_target};
use super::kubernetes::find_cluster;
use super::resource_groups::{db_error, error, ApiError};
use crate::auth::jwt::{create_ticket, EXEC_PURPOSE};
use crate::auth::rbac::{CanManageKubernetes, CanViewKubernetes};
use crate::kubernetes::inspect::{self, ClusterContents};
use crate::kubernetes::spec::{ClusterSpec, Mode};
use crate::AppState;

fn mode_of(cluster: &managed_services::Model) -> Result<Mode, ApiError> {
    serde_json::from_value::<ClusterSpec>(cluster.spec.clone())
        .map(|spec| spec.mode)
        .map_err(|_| {
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "stored cluster spec is invalid",
            )
        })
}

async fn running_nodes(
    state: &AppState,
    cluster_id: Uuid,
) -> Result<Vec<workloads::Model>, ApiError> {
    Workloads::find()
        .filter(workloads::Column::ManagedServiceId.eq(cluster_id))
        .filter(workloads::Column::Status.eq("running"))
        .order_by_asc(workloads::Column::Name)
        .all(&state.db_conn)
        .await
        .map_err(db_error("failed to list cluster nodes"))
}

async fn list_contents(
    CanViewKubernetes(_claims): CanViewKubernetes,
    State(state): State<AppState>,
    Path((group_id, cluster_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<ClusterContents>, ApiError> {
    let cluster = find_cluster(&state, group_id, cluster_id).await?;
    if mode_of(&cluster)? == Mode::Unmanaged {
        return Err(error(
            StatusCode::CONFLICT,
            "an unmanaged cluster is not inspected by the platform",
        ));
    }
    let not_ready = || error(StatusCode::CONFLICT, "the cluster api is not ready yet");
    let server_prefix = format!("{}-server-", cluster.name);
    let server = running_nodes(&state, cluster.id)
        .await?
        .into_iter()
        .find(|node| node.name.starts_with(&server_prefix))
        .ok_or_else(not_ready)?;
    let (host, agent_id) = resolve_agent_target(&state, server.id)
        .await
        .map_err(|_| not_ready())?;
    let ticket = fetch_proxy_ticket(&state, agent_id, &server.id.to_string())
        .await
        .map_err(|_| not_ready())?;
    let url = agent_url("http", &host, &format!("/cluster/{}", server.id));
    let response = agent_call(
        reqwest::Method::GET,
        &url,
        ticket,
        server.id,
        "agent refused cluster listing",
        None,
    )
    .await
    .map_err(|_| not_ready())?;
    let listing = response.text().await.map_err(|_| not_ready())?;
    inspect::parse(&listing).map(Json).ok_or_else(not_ready)
}

async fn issue_shell_ticket(
    CanManageKubernetes(claims): CanManageKubernetes,
    State(state): State<AppState>,
    Path((group_id, cluster_id, node_id)): Path<(Uuid, Uuid, Uuid)>,
) -> Result<Json<Value>, ApiError> {
    let cluster = find_cluster(&state, group_id, cluster_id).await?;
    if mode_of(&cluster)? == Mode::Managed {
        return Err(error(
            StatusCode::CONFLICT,
            "node shells are only available for unmanaged clusters",
        ));
    }
    if !running_nodes(&state, cluster.id)
        .await?
        .iter()
        .any(|node| node.id == node_id)
    {
        return Err(error(StatusCode::NOT_FOUND, "node is not running"));
    }
    let ticket = create_ticket(EXEC_PURPOSE, node_id, claims.user_id).map_err(|_| {
        error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "failed to issue shell ticket",
        )
    })?;
    tracing::info!(user_id = %claims.user_id, cluster_id = %cluster_id, node_id = %node_id, "node shell ticket issued");
    Ok(Json(json!({ "ticket": ticket })))
}

pub fn kubernetes_node_routes() -> Router<AppState> {
    Router::new()
        .route(
            "/resource-groups/{id}/kubernetes/{cluster_id}/contents",
            get(list_contents),
        )
        .route(
            "/resource-groups/{id}/kubernetes/{cluster_id}/nodes/{node_id}/shell/ticket",
            post(issue_shell_ticket),
        )
}
