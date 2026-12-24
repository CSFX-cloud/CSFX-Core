use axum::http::StatusCode;
use chrono::Utc;
use entity::{entities::managed_services, ManagedServices, Vaults};
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, DatabaseTransaction, EntityTrait,
    IntoActiveModel, QueryFilter, QueryOrder, SqlErr, TransactionTrait,
};
use serde::{de::DeserializeOwned, Serialize};
use shared::managed_service_status as status;
use uuid::Uuid;

use super::resource_groups::{db_error, error, load_group, ApiError};
use crate::managed_services::quota::{self, Resources};
use crate::{vault_service, vault_store, AppState};

pub(super) fn parse_spec<T: DeserializeOwned>(
    service: &managed_services::Model,
) -> Result<T, ApiError> {
    serde_json::from_value(service.spec.clone()).map_err(|_| {
        error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "stored managed service spec is invalid",
        )
    })
}

fn encode_spec(spec: &impl Serialize) -> Result<serde_json::Value, ApiError> {
    serde_json::to_value(spec)
        .map_err(|_| error(StatusCode::BAD_REQUEST, "invalid managed service spec"))
}

async fn ensure_within_quota(
    db: &DatabaseTransaction,
    group_id: Uuid,
    service_id: Option<Uuid>,
    wanted: Resources,
) -> Result<(), ApiError> {
    quota::lock_group(db, group_id)
        .await
        .map_err(db_error("failed to lock quota"))?;
    let violation = quota::violation(db, group_id, service_id, wanted)
        .await
        .map_err(db_error("failed to check quota"))?;
    match violation {
        Some(message) => Err(error(StatusCode::CONFLICT, message)),
        None => Ok(()),
    }
}

fn new_service(
    group_id: Uuid,
    kind: &str,
    name: String,
    spec: serde_json::Value,
) -> managed_services::ActiveModel {
    managed_services::ActiveModel {
        id: Set(Uuid::new_v4()),
        resource_group_id: Set(group_id),
        kind: Set(kind.to_string()),
        name: Set(name),
        spec: Set(spec),
        status: Set(status::PROVISIONING.to_string()),
        status_reason: Set(None),
        version: Set(1),
        observed: Set(None),
        credential_hash: Set(None),
        attempts: Set(0),
        next_reconcile_at: Set(None),
        locked_until: Set(None),
        lock_owner: Set(None),
        created_at: Set(Utc::now().naive_utc()),
        updated_at: Set(None),
    }
}

pub(super) async fn create(
    state: &AppState,
    group_id: Uuid,
    kind: &str,
    name: String,
    spec: &impl Serialize,
    wanted: Resources,
) -> Result<managed_services::Model, ApiError> {
    let service = new_service(group_id, kind, name, encode_spec(spec)?);
    let transaction = state
        .db_conn
        .begin()
        .await
        .map_err(db_error("failed to start transaction"))?;
    ensure_within_quota(&transaction, group_id, None, wanted).await?;
    let stored = service
        .insert(&transaction)
        .await
        .map_err(|cause| match cause.sql_err() {
            Some(SqlErr::UniqueConstraintViolation(_)) => {
                error(StatusCode::CONFLICT, "name is already used")
            }
            _ => db_error("failed to store managed service")(cause),
        })?;
    transaction
        .commit()
        .await
        .map_err(db_error("failed to commit managed service"))?;
    Ok(stored)
}

pub(super) async fn find(
    state: &AppState,
    group_id: Uuid,
    kind: &str,
    service_id: Uuid,
) -> Result<managed_services::Model, ApiError> {
    load_group(state, group_id).await?;
    ManagedServices::find_by_id(service_id)
        .filter(managed_services::Column::ResourceGroupId.eq(group_id))
        .filter(managed_services::Column::Kind.eq(kind))
        .one(&state.db_conn)
        .await
        .map_err(db_error("failed to find managed service"))?
        .ok_or_else(|| error(StatusCode::NOT_FOUND, "managed service not found"))
}

pub(super) async fn list(
    state: &AppState,
    group_id: Uuid,
    kind: &str,
) -> Result<Vec<managed_services::Model>, ApiError> {
    load_group(state, group_id).await?;
    ManagedServices::find()
        .filter(managed_services::Column::ResourceGroupId.eq(group_id))
        .filter(managed_services::Column::Kind.eq(kind))
        .order_by_asc(managed_services::Column::Name)
        .all(&state.db_conn)
        .await
        .map_err(db_error("failed to list managed services"))
}

fn changed(service: &managed_services::Model) -> managed_services::ActiveModel {
    let version = service.version;
    let mut active = service.clone().into_active_model();
    active.version = Set(version.saturating_add(1));
    active.next_reconcile_at = Set(None);
    active.updated_at = Set(Some(Utc::now().naive_utc()));
    active
}

pub(super) async fn update_spec(
    state: &AppState,
    service: &managed_services::Model,
    spec: &impl Serialize,
    wanted: Resources,
) -> Result<managed_services::Model, ApiError> {
    if service.status == status::DELETING {
        return Err(error(
            StatusCode::CONFLICT,
            "managed service is being deleted",
        ));
    }
    let mut active = changed(service);
    active.spec = Set(encode_spec(spec)?);
    let transaction = state
        .db_conn
        .begin()
        .await
        .map_err(db_error("failed to start transaction"))?;
    ensure_within_quota(
        &transaction,
        service.resource_group_id,
        Some(service.id),
        wanted,
    )
    .await?;
    let updated = active
        .update(&transaction)
        .await
        .map_err(db_error("failed to update managed service"))?;
    transaction
        .commit()
        .await
        .map_err(db_error("failed to commit managed service"))?;
    Ok(updated)
}

pub(super) async fn mark_deleting(
    state: &AppState,
    service: &managed_services::Model,
) -> Result<(), ApiError> {
    let mut active = changed(service);
    active.status = Set(status::DELETING.to_string());
    active
        .update(&state.db_conn)
        .await
        .map_err(db_error("failed to mark managed service for deletion"))?;
    Ok(())
}

pub(super) async fn read_secret(
    state: &AppState,
    service_id: Uuid,
    name: &str,
) -> Result<String, ApiError> {
    let vault = Vaults::find_by_id(service_id)
        .one(&state.db_conn)
        .await
        .map_err(db_error("failed to find managed service secrets"))?
        .ok_or_else(|| {
            error(
                StatusCode::CONFLICT,
                "managed service is not provisioned yet",
            )
        })?;
    let unavailable = || error(StatusCode::SERVICE_UNAVAILABLE, "secret store unavailable");
    let bao = vault_service::openbao(state).map_err(|_| unavailable())?;
    vault_store::read_secret(bao, vault_service::scope_of(&vault), name, None)
        .await
        .map(|secret| secret.value)
        .map_err(|_| unavailable())
}
