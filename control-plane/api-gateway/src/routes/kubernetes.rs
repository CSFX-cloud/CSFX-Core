use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::Json,
    routing::{get, post, put},
    Router,
};
use entity::{
    entities::{managed_services, resource_group_quotas, resource_groups, services, workloads},
    ResourceGroupQuotas, Services, Workloads,
};
use sea_orm::{
    sea_query::OnConflict, ActiveValue::Set, ColumnTrait, EntityTrait, QueryFilter, QueryOrder,
};
use serde::{Deserialize, Serialize};
use shared::validate::is_dns_label;
use uuid::Uuid;

use super::managed_services as store;
use super::resource_group_network::parse_cidr;
use super::resource_groups::{db_error, error, load_group, ApiError};
use crate::auth::rbac::{CanManageKubernetes, CanManageSystem, CanViewKubernetes};
use crate::kubernetes::{
    self, pki, pki::KubeconfigRequest, spec::ClusterSpec, spec::Mode, spec::NodePool,
};
use crate::managed_services::quota::Resources;
use crate::AppState;

const MAX_NAME_LENGTH: usize = 30;
const KUBECONFIG_LIFETIME: time::Duration = time::Duration::hours(8);
const RESERVED_RANGES: [&str; 2] = ["10.42.0.0/16", "10.43.0.0/16"];

#[derive(Debug, Deserialize)]
pub struct CreateClusterRequest {
    pub name: String,
    #[serde(flatten)]
    pub spec: ClusterSpec,
}

#[derive(Debug, Deserialize)]
pub struct UpdatePoolsRequest {
    pub pools: Vec<NodePool>,
}

#[derive(Debug, Serialize)]
pub struct NodeResponse {
    pub id: Uuid,
    pub name: String,
    pub status: String,
    pub agent_id: Option<Uuid>,
}

#[derive(Debug, Serialize)]
pub struct ClusterResponse {
    pub id: Uuid,
    pub name: String,
    #[serde(flatten)]
    pub spec: ClusterSpec,
    pub status: String,
    pub status_reason: Option<String>,
    pub endpoint: Option<String>,
    pub nodes: Vec<NodeResponse>,
    pub created_at: chrono::NaiveDateTime,
}

#[derive(Debug, Serialize)]
pub struct KubeconfigResponse {
    pub kubeconfig: String,
    pub expires_at: i64,
}

#[derive(Debug, Serialize)]
pub struct VersionList {
    pub versions: Vec<String>,
}

fn overlaps_pod_network(cidr: &str) -> bool {
    let Some(requested) = parse_cidr(cidr) else {
        return false;
    };
    RESERVED_RANGES
        .iter()
        .filter_map(|range| parse_cidr(range))
        .any(|range| range.overlaps(&requested))
}

fn validate_new(
    group: &resource_groups::Model,
    request: &CreateClusterRequest,
) -> Result<(), ApiError> {
    if !is_dns_label(&request.name, false) || request.name.len() > MAX_NAME_LENGTH {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "name must be a lowercase dns label of at most 30 characters",
        ));
    }
    request
        .spec
        .validate()
        .map_err(|message| error(StatusCode::BAD_REQUEST, message))?;
    if overlaps_pod_network(&group.internal_cidr) {
        return Err(error(
            StatusCode::CONFLICT,
            "the resource group range overlaps the pod or service network",
        ));
    }
    let images = kubernetes::images();
    if images.is_empty() {
        return Err(error(
            StatusCode::SERVICE_UNAVAILABLE,
            "no kubernetes node images are configured",
        ));
    }
    if !images.contains_key(&request.spec.version) {
        return Err(error(StatusCode::BAD_REQUEST, "unknown kubernetes version"));
    }
    Ok(())
}

pub(super) async fn find_cluster(
    state: &AppState,
    group_id: Uuid,
    cluster_id: Uuid,
) -> Result<managed_services::Model, ApiError> {
    store::find(state, group_id, kubernetes::KIND, cluster_id).await
}

async fn responses(
    state: &AppState,
    clusters: Vec<managed_services::Model>,
) -> Result<Vec<ClusterResponse>, ApiError> {
    let ids: Vec<Uuid> = clusters.iter().map(|cluster| cluster.id).collect();
    let nodes = Workloads::find()
        .filter(workloads::Column::ManagedServiceId.is_in(ids.clone()))
        .order_by_asc(workloads::Column::Name)
        .all(&state.db_conn)
        .await
        .map_err(db_error("failed to list cluster nodes"))?;
    let endpoints = Services::find()
        .filter(services::Column::ManagedServiceId.is_in(ids))
        .all(&state.db_conn)
        .await
        .map_err(db_error("failed to list cluster endpoints"))?;
    clusters
        .into_iter()
        .map(|cluster| response(cluster, &nodes, &endpoints))
        .collect()
}

fn response(
    cluster: managed_services::Model,
    nodes: &[workloads::Model],
    endpoints: &[services::Model],
) -> Result<ClusterResponse, ApiError> {
    let spec = store::parse_spec(&cluster)?;
    Ok(ClusterResponse {
        endpoint: endpoints
            .iter()
            .find(|service| service.managed_service_id == Some(cluster.id))
            .map(|service| format!("https://{}:{}", service.vip, kubernetes::config::API_PORT)),
        nodes: nodes
            .iter()
            .filter(|node| node.managed_service_id == Some(cluster.id))
            .map(|node| NodeResponse {
                id: node.id,
                name: node.name.clone(),
                status: node.status.clone(),
                agent_id: node.assigned_agent_id,
            })
            .collect(),
        id: cluster.id,
        name: cluster.name,
        spec,
        status: cluster.status,
        status_reason: cluster.status_reason,
        created_at: cluster.created_at,
    })
}

async fn single(
    state: &AppState,
    cluster: managed_services::Model,
) -> Result<Json<ClusterResponse>, ApiError> {
    responses(state, vec![cluster])
        .await?
        .pop()
        .map(Json)
        .ok_or_else(|| error(StatusCode::NOT_FOUND, "cluster not found"))
}

async fn list_versions(
    CanViewKubernetes(_claims): CanViewKubernetes,
    Path(_group_id): Path<Uuid>,
) -> Json<VersionList> {
    Json(VersionList {
        versions: kubernetes::images().into_keys().collect(),
    })
}

async fn list_clusters(
    CanViewKubernetes(_claims): CanViewKubernetes,
    State(state): State<AppState>,
    Path(group_id): Path<Uuid>,
) -> Result<Json<Vec<ClusterResponse>>, ApiError> {
    let clusters = store::list(&state, group_id, kubernetes::KIND).await?;
    responses(&state, clusters).await.map(Json)
}

async fn create_cluster(
    CanManageKubernetes(claims): CanManageKubernetes,
    State(state): State<AppState>,
    Path(group_id): Path<Uuid>,
    Json(request): Json<CreateClusterRequest>,
) -> Result<(StatusCode, Json<ClusterResponse>), ApiError> {
    let group = load_group(&state, group_id).await?;
    validate_new(&group, &request)?;
    let wanted = request.spec.resources();
    let cluster = store::create(
        &state,
        group_id,
        kubernetes::KIND,
        request.name,
        &request.spec,
        wanted,
    )
    .await?;
    tracing::info!(user_id = %claims.user_id, cluster_id = %cluster.id, "cluster created");
    let body = single(&state, cluster).await?;
    Ok((StatusCode::CREATED, body))
}

async fn get_cluster(
    CanViewKubernetes(_claims): CanViewKubernetes,
    State(state): State<AppState>,
    Path((group_id, cluster_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<ClusterResponse>, ApiError> {
    let cluster = find_cluster(&state, group_id, cluster_id).await?;
    single(&state, cluster).await
}

async fn update_pools(
    CanManageKubernetes(claims): CanManageKubernetes,
    State(state): State<AppState>,
    Path((group_id, cluster_id)): Path<(Uuid, Uuid)>,
    Json(request): Json<UpdatePoolsRequest>,
) -> Result<Json<ClusterResponse>, ApiError> {
    let cluster = find_cluster(&state, group_id, cluster_id).await?;
    let mut spec: ClusterSpec = store::parse_spec(&cluster)?;
    spec.pools = request.pools;
    spec.validate()
        .map_err(|message| error(StatusCode::BAD_REQUEST, message))?;
    if spec.mode == Mode::Unmanaged {
        return Err(error(
            StatusCode::CONFLICT,
            "node pools of an unmanaged cluster cannot be changed",
        ));
    }
    let updated = store::update_spec(&state, &cluster, &spec, spec.resources()).await?;
    tracing::info!(user_id = %claims.user_id, cluster_id = %cluster_id, "cluster pools updated");
    single(&state, updated).await
}

async fn delete_cluster(
    CanManageKubernetes(claims): CanManageKubernetes,
    State(state): State<AppState>,
    Path((group_id, cluster_id)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    let cluster = find_cluster(&state, group_id, cluster_id).await?;
    store::mark_deleting(&state, &cluster).await?;
    tracing::info!(user_id = %claims.user_id, cluster_id = %cluster_id, "cluster deletion requested");
    Ok(StatusCode::ACCEPTED)
}

async fn create_kubeconfig(
    CanManageKubernetes(claims): CanManageKubernetes,
    State(state): State<AppState>,
    Path((group_id, cluster_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<KubeconfigResponse>, ApiError> {
    let cluster = find_cluster(&state, group_id, cluster_id).await?;
    let not_ready = || error(StatusCode::CONFLICT, "cluster is not provisioned yet");
    let endpoint = Services::find()
        .filter(services::Column::ManagedServiceId.eq(cluster.id))
        .one(&state.db_conn)
        .await
        .map_err(db_error("failed to find cluster endpoint"))?
        .ok_or_else(not_ready)?;
    let access = pki::admin_kubeconfig(&KubeconfigRequest {
        server_ca_pem: &store::read_secret(&state, cluster.id, pki::SERVER_CA).await?,
        client_ca_pem: &store::read_secret(&state, cluster.id, pki::CLIENT_CA).await?,
        client_ca_key_pem: &store::read_secret(&state, cluster.id, pki::CLIENT_CA_KEY).await?,
        cluster: &cluster.name,
        server_url: &format!("https://{}:{}", endpoint.vip, kubernetes::config::API_PORT),
        user: &claims.username,
        lifetime: KUBECONFIG_LIFETIME,
    })
    .map_err(|_| {
        error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "failed to issue kubeconfig",
        )
    })?;
    tracing::info!(user_id = %claims.user_id, cluster_id = %cluster_id, "kubeconfig issued");
    Ok(Json(KubeconfigResponse {
        kubeconfig: access.kubeconfig,
        expires_at: access.expires_at.unix_timestamp(),
    }))
}

async fn set_quota(
    CanManageSystem(claims): CanManageSystem,
    State(state): State<AppState>,
    Path(group_id): Path<Uuid>,
    Json(limits): Json<Resources>,
) -> Result<StatusCode, ApiError> {
    load_group(&state, group_id).await?;
    let limit = |value: i64| (value > 0).then_some(value);
    let row = resource_group_quotas::ActiveModel {
        resource_group_id: Set(group_id),
        cpu_millicores: Set(limit(limits.cpu_millicores)),
        memory_bytes: Set(limit(limits.memory_bytes)),
        storage_bytes: Set(limit(limits.storage_bytes)),
    };
    ResourceGroupQuotas::insert(row)
        .on_conflict(
            OnConflict::column(resource_group_quotas::Column::ResourceGroupId)
                .update_columns([
                    resource_group_quotas::Column::CpuMillicores,
                    resource_group_quotas::Column::MemoryBytes,
                    resource_group_quotas::Column::StorageBytes,
                ])
                .to_owned(),
        )
        .exec(&state.db_conn)
        .await
        .map_err(db_error("failed to store quota"))?;
    tracing::info!(user_id = %claims.user_id, resource_group_id = %group_id, "quota updated");
    Ok(StatusCode::NO_CONTENT)
}

pub fn kubernetes_routes() -> Router<AppState> {
    Router::new()
        .route(
            "/resource-groups/{id}/kubernetes",
            get(list_clusters).post(create_cluster),
        )
        .route(
            "/resource-groups/{id}/kubernetes/versions",
            get(list_versions),
        )
        .route(
            "/resource-groups/{id}/kubernetes/{cluster_id}",
            get(get_cluster).delete(delete_cluster),
        )
        .route(
            "/resource-groups/{id}/kubernetes/{cluster_id}/pools",
            put(update_pools),
        )
        .route(
            "/resource-groups/{id}/kubernetes/{cluster_id}/kubeconfig",
            post(create_kubeconfig),
        )
        .route("/resource-groups/{id}/quota", put(set_quota))
}
