use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::Json,
    routing::get,
    Router,
};
use chrono::{DateTime, Duration, Utc};
use entity::{
    entities::{managed_services, services, workloads},
    Services, Workloads,
};
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter, QueryOrder};
use serde::{Deserialize, Serialize};
use shared::managed_service_status as status;
use shared::validate::is_dns_label;
use uuid::Uuid;

use super::managed_services as store;
use super::resource_groups::{db_error, error, load_group, ApiError};
use crate::auth::rbac::{CanManageDatabases, CanViewDatabases};
use crate::databases::spec::{DatabaseSpec, Restore, Retirement, Tier};
use crate::databases::{self, guest, secrets};
use crate::kubernetes::spec::NodeSize;
use crate::AppState;

const MAX_NAME_LENGTH: usize = 30;
const DEFAULT_DATABASE: &str = "app";
const DEFAULT_REPLICAS: u8 = 2;
const DEFAULT_RETENTION_DAYS: u8 = 7;
const MAX_KEEP_DAYS: i64 = 365;

#[derive(Debug, Deserialize)]
pub struct RestoreRequest {
    pub source_id: Uuid,
    pub target_time: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct CreateDatabaseRequest {
    pub name: String,
    pub version: Option<String>,
    pub tier: Tier,
    pub replicas: Option<u8>,
    #[serde(flatten)]
    pub size: NodeSize,
    #[serde(default)]
    pub synchronous: bool,
    #[serde(default)]
    pub pooler: bool,
    pub backup_retention_days: Option<u8>,
    pub database: Option<String>,
    pub owner: Option<String>,
    pub restore: Option<RestoreRequest>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateDatabaseRequest {
    pub replicas: Option<u8>,
    pub cpu_millicores: Option<i32>,
    pub memory_bytes: Option<i64>,
    pub disk_gb: Option<i32>,
    pub synchronous: Option<bool>,
}

#[derive(Debug, Deserialize)]
pub struct DeleteQuery {
    pub keep_backups_days: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct DatabaseNode {
    pub id: Uuid,
    pub name: String,
    pub status: String,
    pub agent_id: Option<Uuid>,
}

#[derive(Debug, Serialize)]
pub struct DatabaseResponse {
    pub id: Uuid,
    pub name: String,
    #[serde(flatten)]
    pub spec: DatabaseSpec,
    pub status: String,
    pub status_reason: Option<String>,
    pub host: Option<String>,
    pub address: Option<String>,
    pub primary_port: u16,
    pub replica_port: u16,
    pub nodes: Vec<DatabaseNode>,
    pub created_at: chrono::NaiveDateTime,
}

pub(super) async fn find_database(
    state: &AppState,
    group_id: Uuid,
    database_id: Uuid,
) -> Result<managed_services::Model, ApiError> {
    store::find(state, group_id, databases::KIND, database_id).await
}

pub(super) async fn nodes_of(
    state: &AppState,
    ids: Vec<Uuid>,
) -> Result<Vec<workloads::Model>, ApiError> {
    Workloads::find()
        .filter(workloads::Column::ManagedServiceId.is_in(ids))
        .order_by_asc(workloads::Column::Name)
        .all(&state.db_conn)
        .await
        .map_err(db_error("failed to list database nodes"))
}

fn response(
    database: managed_services::Model,
    nodes: &[workloads::Model],
    endpoints: &[services::Model],
) -> Result<DatabaseResponse, ApiError> {
    let endpoint = endpoints
        .iter()
        .find(|service| service.managed_service_id == Some(database.id));
    Ok(DatabaseResponse {
        spec: store::parse_spec(&database)?,
        host: endpoint.map(|_| secrets::endpoint_host(database.resource_group_id, &database.name)),
        address: endpoint.map(|service| service.vip.clone()),
        primary_port: secrets::PRIMARY_PORT,
        replica_port: secrets::REPLICA_PORT,
        nodes: nodes
            .iter()
            .filter(|node| node.managed_service_id == Some(database.id))
            .map(|node| DatabaseNode {
                id: node.id,
                name: node.name.clone(),
                status: node.status.clone(),
                agent_id: node.assigned_agent_id,
            })
            .collect(),
        id: database.id,
        name: database.name,
        status: database.status,
        status_reason: database.status_reason,
        created_at: database.created_at,
    })
}

async fn responses(
    state: &AppState,
    found: Vec<managed_services::Model>,
) -> Result<Vec<DatabaseResponse>, ApiError> {
    let ids: Vec<Uuid> = found.iter().map(|database| database.id).collect();
    let nodes = nodes_of(state, ids.clone()).await?;
    let endpoints = Services::find()
        .filter(services::Column::ManagedServiceId.is_in(ids))
        .all(&state.db_conn)
        .await
        .map_err(db_error("failed to list database endpoints"))?;
    found
        .into_iter()
        .map(|database| response(database, &nodes, &endpoints))
        .collect()
}

async fn single(
    state: &AppState,
    database: managed_services::Model,
) -> Result<Json<DatabaseResponse>, ApiError> {
    responses(state, vec![database])
        .await?
        .pop()
        .map(Json)
        .ok_or_else(|| error(StatusCode::NOT_FOUND, "database not found"))
}

async fn list_versions(
    CanViewDatabases(_claims): CanViewDatabases,
    Path(_group_id): Path<Uuid>,
) -> Json<Vec<String>> {
    Json(databases::images().into_keys().collect())
}

async fn list_databases(
    CanViewDatabases(_claims): CanViewDatabases,
    State(state): State<AppState>,
    Path(group_id): Path<Uuid>,
) -> Result<Json<Vec<DatabaseResponse>>, ApiError> {
    let found = store::list(&state, group_id, databases::KIND).await?;
    responses(&state, found).await.map(Json)
}

async fn get_database(
    CanViewDatabases(_claims): CanViewDatabases,
    State(state): State<AppState>,
    Path((group_id, database_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<DatabaseResponse>, ApiError> {
    let database = find_database(&state, group_id, database_id).await?;
    single(&state, database).await
}

async fn ensure_restorable(
    state: &AppState,
    source: &managed_services::Model,
    target: DateTime<Utc>,
) -> Result<(), ApiError> {
    if target > Utc::now() {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "the restore time must be in the past",
        ));
    }
    if source.status == status::ARCHIVED {
        return Ok(());
    }
    let nodes = nodes_of(state, vec![source.id]).await?;
    let current = guest::status(state, &nodes)
        .await
        .map_err(|cause| error(StatusCode::CONFLICT, cause.to_string()))?;
    let covered = current
        .backups
        .iter()
        .flat_map(|backups| &backups.items)
        .any(|backup| !backup.failed && backup.finished_at <= target);
    if covered {
        return Ok(());
    }
    Err(error(
        StatusCode::CONFLICT,
        "no backup finished before the restore time",
    ))
}

async fn restored_spec(
    state: &AppState,
    group_id: Uuid,
    request: RestoreRequest,
) -> Result<(DatabaseSpec, Restore), ApiError> {
    let source = find_database(state, group_id, request.source_id).await?;
    let spec: DatabaseSpec = store::parse_spec(&source)?;
    if spec.backup_retention_days == 0 {
        return Err(error(
            StatusCode::CONFLICT,
            "the source database has no backups",
        ));
    }
    ensure_restorable(state, &source, request.target_time).await?;
    let restore = Restore {
        source_id: source.id,
        target_time: request.target_time.naive_utc(),
    };
    Ok((spec, restore))
}

async fn spec_of(
    state: &AppState,
    group_id: Uuid,
    request: CreateDatabaseRequest,
) -> Result<DatabaseSpec, ApiError> {
    let source = match request.restore {
        Some(restore) => Some(restored_spec(state, group_id, restore).await?),
        None => None,
    };
    let named = |given: Option<String>, pick: fn(&DatabaseSpec) -> &String| match &source {
        Some((spec, _)) => pick(spec).clone(),
        None => given.unwrap_or_else(|| DEFAULT_DATABASE.to_string()),
    };
    let version = match &source {
        Some((spec, _)) => Some(spec.version.clone()),
        None => request
            .version
            .or_else(|| databases::images().into_keys().next_back()),
    };
    Ok(DatabaseSpec {
        version: version.unwrap_or_default(),
        tier: request.tier,
        replicas: request.replicas.unwrap_or(match request.tier {
            Tier::Single => 0,
            Tier::Ha => DEFAULT_REPLICAS,
        }),
        size: request.size,
        synchronous: request.synchronous,
        pooler: request.pooler,
        backup_retention_days: request
            .backup_retention_days
            .unwrap_or(DEFAULT_RETENTION_DAYS),
        database: named(request.database, |spec| &spec.database),
        owner: named(request.owner, |spec| &spec.owner),
        restore: source.map(|(_, restore)| restore),
        retirement: None,
    })
}

fn ensure_offered(version: &str) -> Result<(), ApiError> {
    let images = databases::images();
    if images.is_empty() {
        return Err(error(
            StatusCode::SERVICE_UNAVAILABLE,
            "no database images are configured",
        ));
    }
    if !images.contains_key(version) {
        return Err(error(StatusCode::BAD_REQUEST, "unknown database version"));
    }
    Ok(())
}

fn valid(spec: &DatabaseSpec) -> Result<(), ApiError> {
    spec.validate()
        .map_err(|message| error(StatusCode::BAD_REQUEST, message))
}

async fn create_database(
    CanManageDatabases(claims): CanManageDatabases,
    State(state): State<AppState>,
    Path(group_id): Path<Uuid>,
    Json(request): Json<CreateDatabaseRequest>,
) -> Result<(StatusCode, Json<DatabaseResponse>), ApiError> {
    load_group(&state, group_id).await?;
    let name = request.name.clone();
    if !is_dns_label(&name, false) || name.len() > MAX_NAME_LENGTH {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "name must be a lowercase dns label of at most 30 characters",
        ));
    }
    let spec = spec_of(&state, group_id, request).await?;
    ensure_offered(&spec.version)?;
    valid(&spec)?;
    let wanted = spec.resources();
    let database = store::create(&state, group_id, databases::KIND, name, &spec, wanted).await?;
    tracing::info!(user_id = %claims.user_id, database_id = %database.id, "database created");
    Ok((StatusCode::CREATED, single(&state, database).await?))
}

fn updated_spec(
    mut spec: DatabaseSpec,
    request: &UpdateDatabaseRequest,
) -> Result<DatabaseSpec, ApiError> {
    if spec.retirement.is_some() {
        return Err(error(
            StatusCode::CONFLICT,
            "an archived database cannot be changed",
        ));
    }
    if request.disk_gb.is_some_and(|size| size < spec.size.disk_gb) {
        return Err(error(StatusCode::BAD_REQUEST, "storage can only grow"));
    }
    spec.replicas = request.replicas.unwrap_or(spec.replicas);
    spec.synchronous = request.synchronous.unwrap_or(spec.synchronous);
    spec.size = NodeSize {
        cpu_millicores: request.cpu_millicores.unwrap_or(spec.size.cpu_millicores),
        memory_bytes: request.memory_bytes.unwrap_or(spec.size.memory_bytes),
        disk_gb: request.disk_gb.unwrap_or(spec.size.disk_gb),
    };
    valid(&spec)?;
    Ok(spec)
}

async fn update_database(
    CanManageDatabases(claims): CanManageDatabases,
    State(state): State<AppState>,
    Path((group_id, database_id)): Path<(Uuid, Uuid)>,
    Json(request): Json<UpdateDatabaseRequest>,
) -> Result<Json<DatabaseResponse>, ApiError> {
    let database = find_database(&state, group_id, database_id).await?;
    let spec = updated_spec(store::parse_spec(&database)?, &request)?;
    let updated = store::update_spec(&state, &database, &spec, spec.resources()).await?;
    tracing::info!(user_id = %claims.user_id, database_id = %database_id, "database updated");
    single(&state, updated).await
}

fn retired_spec(mut spec: DatabaseSpec, keep_days: i64) -> Result<DatabaseSpec, ApiError> {
    if !(1..=MAX_KEEP_DAYS).contains(&keep_days) {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "backups can be kept for 1 to 365 days",
        ));
    }
    if spec.backup_retention_days == 0 || spec.retirement.is_some() {
        return Err(error(
            StatusCode::CONFLICT,
            "this database has no backups to keep or is archived already",
        ));
    }
    let now = Utc::now().naive_utc();
    spec.retirement = Some(Retirement {
        requested_at: now,
        keep_until: now + Duration::days(keep_days),
    });
    Ok(spec)
}

async fn delete_database(
    CanManageDatabases(claims): CanManageDatabases,
    State(state): State<AppState>,
    Path((group_id, database_id)): Path<(Uuid, Uuid)>,
    Query(query): Query<DeleteQuery>,
) -> Result<StatusCode, ApiError> {
    let database = find_database(&state, group_id, database_id).await?;
    match query.keep_backups_days {
        Some(days) => {
            let spec = retired_spec(store::parse_spec(&database)?, days)?;
            store::update_spec(&state, &database, &spec, spec.resources()).await?;
        }
        None => store::mark_deleting(&state, &database).await?,
    }
    tracing::info!(user_id = %claims.user_id, database_id = %database_id, "database deletion requested");
    Ok(StatusCode::ACCEPTED)
}

pub fn database_routes() -> Router<AppState> {
    Router::new()
        .route(
            "/resource-groups/{id}/databases",
            get(list_databases).post(create_database),
        )
        .route(
            "/resource-groups/{id}/databases/versions",
            get(list_versions),
        )
        .route(
            "/resource-groups/{id}/databases/{database_id}",
            get(get_database)
                .patch(update_database)
                .delete(delete_database),
        )
}
