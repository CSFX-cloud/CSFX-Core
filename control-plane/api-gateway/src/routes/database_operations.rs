use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::Json,
    routing::{get, post},
    Router,
};
use entity::{entities::managed_services, Vaults};
use sea_orm::EntityTrait;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use shared::env_secrets::VaultRef;
use uuid::Uuid;

use super::databases::{find_database, nodes_of};
use super::managed_services::{parse_spec, read_secret};
use super::resource_groups::{db_error, error, ApiError};
use crate::auth::jwt::Claims;
use crate::auth::rbac::{CanManageDatabases, CanViewDatabases};
use crate::databases::guest::{self, DatabaseStatus, GuestError};
use crate::databases::secrets::{self, owner_secrets, BINDABLE_SECRETS, OWNER_PASSWORD};
use crate::databases::spec::DatabaseSpec;
use crate::managed_services::children::random_secret;
use crate::vault_store::{self, SecretWrite};
use crate::{vault_service, workload_secrets, AppState};

const MAX_SQL_BYTES: usize = 32 * 1024;

type DatabasePath = Path<(Uuid, Uuid)>;

#[derive(Debug, Deserialize)]
pub struct RowsQuery {
    pub schema: String,
    pub table: String,
    #[serde(default)]
    pub offset: u32,
}

#[derive(Deserialize)]
pub struct SqlRequest {
    pub sql: String,
}

#[derive(Debug, Deserialize)]
pub struct SwitchoverRequest {
    pub candidate: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Credentials {
    pub username: String,
    pub database: String,
    pub password: String,
    pub url: String,
    pub read_only_url: String,
    pub ca_certificate: String,
}

fn guest_error(cause: GuestError) -> ApiError {
    let status = match cause {
        GuestError::Unreachable => StatusCode::SERVICE_UNAVAILABLE,
        GuestError::Rejected(_) => StatusCode::CONFLICT,
    };
    error(status, cause.to_string())
}

async fn ask(
    state: &AppState,
    (group_id, database_id): (Uuid, Uuid),
    command: &str,
    arguments: Value,
) -> Result<Json<Value>, ApiError> {
    let database = find_database(state, group_id, database_id).await?;
    let nodes = nodes_of(state, vec![database.id]).await?;
    guest::on_leader(state, &nodes, command, &arguments)
        .await
        .map(Json)
        .map_err(guest_error)
}

async fn get_status(
    CanViewDatabases(_claims): CanViewDatabases,
    State(state): State<AppState>,
    Path((group_id, database_id)): DatabasePath,
) -> Result<Json<DatabaseStatus>, ApiError> {
    let database = find_database(&state, group_id, database_id).await?;
    let nodes = nodes_of(&state, vec![database.id]).await?;
    guest::status(&state, &nodes)
        .await
        .map(Json)
        .map_err(guest_error)
}

async fn get_schema(
    CanViewDatabases(_claims): CanViewDatabases,
    State(state): State<AppState>,
    Path(target): DatabasePath,
) -> Result<Json<Value>, ApiError> {
    ask(&state, target, "schema", json!({})).await
}

async fn get_insights(
    CanViewDatabases(_claims): CanViewDatabases,
    State(state): State<AppState>,
    Path(target): DatabasePath,
) -> Result<Json<Value>, ApiError> {
    ask(&state, target, "insights", json!({})).await
}

async fn get_rows(
    CanManageDatabases(claims): CanManageDatabases,
    State(state): State<AppState>,
    Path(target): DatabasePath,
    Query(query): Query<RowsQuery>,
) -> Result<Json<Value>, ApiError> {
    tracing::info!(user_id = %claims.user_id, database_id = %target.1, "database rows read");
    let arguments =
        json!({ "schema_name": query.schema, "table": query.table, "offset": query.offset });
    ask(&state, target, "rows", arguments).await
}

async fn run_sql(
    CanManageDatabases(claims): CanManageDatabases,
    State(state): State<AppState>,
    Path(target): DatabasePath,
    Json(request): Json<SqlRequest>,
) -> Result<Json<Value>, ApiError> {
    if request.sql.trim().is_empty() || request.sql.len() > MAX_SQL_BYTES {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "a statement must have between 1 and 32768 bytes",
        ));
    }
    tracing::info!(user_id = %claims.user_id, database_id = %target.1, "database sql executed");
    ask(&state, target, "query", json!({ "sql": request.sql })).await
}

async fn switch_over(
    CanManageDatabases(claims): CanManageDatabases,
    State(state): State<AppState>,
    Path(target): DatabasePath,
    Json(request): Json<SwitchoverRequest>,
) -> Result<Json<Value>, ApiError> {
    tracing::info!(user_id = %claims.user_id, database_id = %target.1, "database switchover requested");
    let arguments = json!({ "candidate": request.candidate });
    ask(&state, target, "switchover", arguments).await
}

async fn start_backup(
    CanManageDatabases(claims): CanManageDatabases,
    State(state): State<AppState>,
    Path(target): DatabasePath,
) -> Result<StatusCode, ApiError> {
    let Json(_) = ask(&state, target, "backup", json!({})).await?;
    tracing::info!(user_id = %claims.user_id, database_id = %target.1, "database backup requested");
    Ok(StatusCode::ACCEPTED)
}

async fn audit(
    state: &AppState,
    claims: &Claims,
    database: &managed_services::Model,
    action: &str,
) -> Result<(), ApiError> {
    vault_service::record_audit(
        &state.db_conn,
        database.id,
        &claims.username,
        action,
        OWNER_PASSWORD,
        "success",
    )
    .await
    .map_err(db_error("failed to record credential access"))
}

async fn credentials_of(
    state: &AppState,
    database: &managed_services::Model,
) -> Result<Credentials, ApiError> {
    let spec: DatabaseSpec = parse_spec(database)?;
    Ok(Credentials {
        username: spec.owner,
        database: spec.database,
        password: read_secret(state, database.id, OWNER_PASSWORD).await?,
        url: read_secret(state, database.id, secrets::URL).await?,
        read_only_url: read_secret(state, database.id, secrets::READ_ONLY_URL).await?,
        ca_certificate: read_secret(state, database.id, secrets::AUTHORITY).await?,
    })
}

async fn get_credentials(
    CanManageDatabases(claims): CanManageDatabases,
    State(state): State<AppState>,
    Path((group_id, database_id)): DatabasePath,
) -> Result<Json<Credentials>, ApiError> {
    let database = find_database(&state, group_id, database_id).await?;
    let credentials = credentials_of(&state, &database).await?;
    audit(&state, &claims, &database, "reveal").await?;
    Ok(Json(credentials))
}

async fn store_password(
    state: &AppState,
    database: &managed_services::Model,
    password: String,
) -> Result<(), ApiError> {
    let unavailable = || error(StatusCode::SERVICE_UNAVAILABLE, "secret store unavailable");
    let vault = Vaults::find_by_id(database.id)
        .one(&state.db_conn)
        .await
        .map_err(db_error("failed to find database secrets"))?
        .ok_or_else(unavailable)?;
    let bao = vault_service::openbao(state).map_err(|_| unavailable())?;
    for (name, value) in owner_secrets(database, &parse_spec(database)?, password) {
        let secret = SecretWrite {
            value,
            expires_at: None,
        };
        vault_store::write_secret(bao, vault_service::scope_of(&vault), name, &secret)
            .await
            .map_err(|_| unavailable())?;
    }
    for name in BINDABLE_SECRETS {
        let reference = VaultRef {
            vault_id: database.id,
            secret: name.to_string(),
        };
        workload_secrets::invalidate(database.resource_group_id, &reference);
    }
    Ok(())
}

async fn rotate_password(
    CanManageDatabases(claims): CanManageDatabases,
    State(state): State<AppState>,
    Path(target): DatabasePath,
) -> Result<Json<Credentials>, ApiError> {
    let database = find_database(&state, target.0, target.1).await?;
    let previous = read_secret(&state, database.id, OWNER_PASSWORD).await?;
    let password = random_secret();
    store_password(&state, &database, password.clone()).await?;
    let arguments = json!({ "password": password });
    if let Err(cause) = ask(&state, target, "set-owner-password", arguments).await {
        store_password(&state, &database, previous).await?;
        return Err(cause);
    }
    audit(&state, &claims, &database, "rotate").await?;
    tracing::info!(user_id = %claims.user_id, database_id = %database.id, "database password rotated");
    credentials_of(&state, &database).await.map(Json)
}

pub fn database_operation_routes() -> Router<AppState> {
    let base = "/resource-groups/{id}/databases/{database_id}";
    Router::new()
        .route(&format!("{base}/status"), get(get_status))
        .route(&format!("{base}/schema"), get(get_schema))
        .route(&format!("{base}/rows"), get(get_rows))
        .route(&format!("{base}/query"), post(run_sql))
        .route(&format!("{base}/insights"), get(get_insights))
        .route(&format!("{base}/switchover"), post(switch_over))
        .route(&format!("{base}/backups"), post(start_backup))
        .route(&format!("{base}/credentials"), get(get_credentials))
        .route(&format!("{base}/credentials/rotate"), post(rotate_password))
}
