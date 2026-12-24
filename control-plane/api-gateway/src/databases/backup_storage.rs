use anyhow::Context;
use entity::{
    entities::{buckets, managed_services, vaults},
    Buckets, Vaults,
};
use reqwest::Method;
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};
use serde_json::json;
use uuid::Uuid;

use super::domain;
use super::secrets::BACKUP_CIPHER;
use super::spec::Restore;
use crate::managed_services::children::call;
use crate::service_client::Service;
use crate::{vault_service, vault_store, AppState};

pub const REGION: &str = "csfx";
const STORAGE_PORT: u16 = 3900;
const BUCKET_NAME: &str = "db-backups";

pub struct BucketKey {
    pub id: String,
    pub secret: String,
}

pub struct RestoreSource {
    pub key: BucketKey,
    pub cipher: String,
}

pub fn storage_host(resource_group_id: Uuid) -> String {
    format!("s3.{}:{STORAGE_PORT}", domain(resource_group_id))
}

pub async fn bucket_of(
    state: &AppState,
    service_id: Uuid,
) -> anyhow::Result<Option<buckets::Model>> {
    Ok(Buckets::find()
        .filter(buckets::Column::ManagedServiceId.eq(service_id))
        .filter(buckets::Column::Status.eq("active"))
        .one(&state.db_conn)
        .await?)
}

pub async fn ensure_bucket(
    state: &AppState,
    service: &managed_services::Model,
) -> anyhow::Result<buckets::Model> {
    if let Some(bucket) = bucket_of(state, service.id).await? {
        return Ok(bucket);
    }
    let body = json!({
        "name": BUCKET_NAME,
        "exposure": "internal",
        "resource_group_id": service.resource_group_id,
        "managed_service_id": service.id,
    });
    call(
        state,
        Service::ObjectStorage,
        Method::POST,
        "/buckets",
        body,
    )
    .await?;
    bucket_of(state, service.id)
        .await?
        .context("object storage does not support managed services yet")
}

pub async fn create_key(
    state: &AppState,
    bucket_id: Uuid,
    name: String,
    permissions: &str,
) -> anyhow::Result<BucketKey> {
    let path = format!("/buckets/{bucket_id}/keys");
    let body = json!({ "name": name, "permissions": permissions });
    let created = call(state, Service::ObjectStorage, Method::POST, &path, body).await?;
    let field = |name: &str| {
        created[name]
            .as_str()
            .map(str::to_string)
            .with_context(|| format!("bucket key response lacks {name}"))
    };
    Ok(BucketKey {
        id: field("garage_key_id")?,
        secret: field("secret_access_key")?,
    })
}

async fn cipher_of(state: &AppState, vault: &vaults::Model) -> anyhow::Result<String> {
    let bao = vault_service::openbao(state)?;
    let secret =
        vault_store::read_secret(bao, vault_service::scope_of(vault), BACKUP_CIPHER, None).await?;
    Ok(secret.value)
}

pub async fn restore_source(
    state: &AppState,
    service: &managed_services::Model,
    restore: &Restore,
) -> anyhow::Result<RestoreSource> {
    let bucket = bucket_of(state, restore.source_id)
        .await?
        .context("the backups of the source database no longer exist")?;
    let vault = Vaults::find_by_id(restore.source_id)
        .filter(vaults::Column::ResourceGroupId.eq(service.resource_group_id))
        .one(&state.db_conn)
        .await?
        .context("the secrets of the source database no longer exist")?;
    Ok(RestoreSource {
        key: create_key(state, bucket.id, format!("restore-{}", service.id), "read").await?,
        cipher: cipher_of(state, &vault).await?,
    })
}
