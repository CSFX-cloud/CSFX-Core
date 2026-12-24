use chrono::Utc;
use entity::{
    entities::{managed_services, vaults, volumes, workloads},
    Vaults, Volumes, Workloads,
};
use reqwest::{Method, StatusCode};
use sea_orm::{ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, QueryFilter};
use serde_json::{json, Value};
use std::collections::HashMap;
use uuid::Uuid;

use crate::routes::ingress_gateways::remove_workload;
use crate::service_client::Service;
use crate::vault_store::{self, SecretWrite};
use crate::{vault_service, AppState};

pub struct Children {
    pub workloads: Vec<workloads::Model>,
    pub volumes: HashMap<String, volumes::Model>,
}

pub fn random_secret() -> String {
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}

pub async fn call(
    state: &AppState,
    target: Service,
    method: Method,
    path: &str,
    body: Value,
) -> anyhow::Result<Value> {
    let (code, response) = state
        .service_client
        .call_json(target, method, path, Some(body))
        .await?;
    if !code.is_success() {
        let message = response
            .as_ref()
            .and_then(|body| body["error"].as_str())
            .unwrap_or("request rejected");
        anyhow::bail!("{path} failed status={code} {message}");
    }
    Ok(response.unwrap_or(Value::Null))
}

pub fn created_id(response: &Value, field: &str) -> anyhow::Result<Uuid> {
    response[field]
        .as_str()
        .and_then(|id| Uuid::parse_str(id).ok())
        .ok_or_else(|| anyhow::anyhow!("create response lacks {field}"))
}

pub async fn has_vault(state: &AppState, service_id: Uuid) -> anyhow::Result<bool> {
    let vault = Vaults::find_by_id(service_id).one(&state.db_conn).await?;
    Ok(vault.is_some())
}

pub async fn create_vault(
    state: &AppState,
    service: &managed_services::Model,
    name: String,
    secrets: Vec<(&'static str, String)>,
) -> anyhow::Result<()> {
    let bao = vault_service::openbao(state)?;
    let vault = vaults::Model {
        id: service.id,
        resource_group_id: service.resource_group_id,
        name,
        sealed: false,
        soft_delete_days: 0,
        created_at: Utc::now().naive_utc(),
    };
    for (name, value) in secrets {
        let secret = SecretWrite {
            value,
            expires_at: None,
        };
        vault_store::write_secret(bao, vault_service::scope_of(&vault), name, &secret).await?;
    }
    vaults::ActiveModel {
        id: Set(vault.id),
        resource_group_id: Set(vault.resource_group_id),
        name: Set(vault.name),
        sealed: Set(false),
        soft_delete_days: Set(vault.soft_delete_days),
        created_at: Set(vault.created_at),
    }
    .insert(&state.db_conn)
    .await?;
    Ok(())
}

pub async fn load_children(state: &AppState, service_id: Uuid) -> anyhow::Result<Children> {
    let workloads = Workloads::find()
        .filter(workloads::Column::ManagedServiceId.eq(service_id))
        .all(&state.db_conn)
        .await?;
    let volumes = Volumes::find()
        .filter(volumes::Column::ManagedServiceId.eq(service_id))
        .all(&state.db_conn)
        .await?
        .into_iter()
        .map(|volume| (volume.name.clone(), volume))
        .collect();
    Ok(Children { workloads, volumes })
}

pub async fn delete_volume(state: &AppState, volume_id: Uuid) -> anyhow::Result<()> {
    let path = format!("/volumes/{volume_id}");
    let (code, _) = state
        .service_client
        .call_json(Service::VolumeManager, Method::DELETE, &path, None)
        .await?;
    if !code.is_success() && code != StatusCode::NOT_FOUND && code != StatusCode::CONFLICT {
        anyhow::bail!("{path} failed status={code}");
    }
    Ok(())
}

async fn create_volume(
    state: &AppState,
    service: &managed_services::Model,
    name: &str,
    size_gb: i32,
) -> anyhow::Result<()> {
    let body = json!({
        "name": name,
        "size_gb": size_gb,
        "resource_group_id": service.resource_group_id,
        "managed_service_id": service.id,
    });
    let created = call(
        state,
        Service::VolumeManager,
        Method::POST,
        "/volumes",
        body,
    )
    .await?;
    let id = created_id(&created, "id")?;
    let owned = Volumes::find_by_id(id)
        .one(&state.db_conn)
        .await?
        .is_some_and(|volume| volume.managed_service_id == Some(service.id));
    if owned {
        return Ok(());
    }
    delete_volume(state, id).await?;
    anyhow::bail!("volume manager does not support managed services yet")
}

pub async fn ready_volume<'a>(
    state: &AppState,
    service: &managed_services::Model,
    name: &str,
    size_gb: i32,
    children: &'a Children,
) -> anyhow::Result<Option<&'a volumes::Model>> {
    let Some(volume) = children.volumes.get(name) else {
        create_volume(state, service, name, size_gb).await?;
        return Ok(None);
    };
    match volume.status.as_str() {
        "available" => Ok(Some(volume)),
        "error" => delete_volume(state, volume.id).await.map(|()| None),
        _ => Ok(None),
    }
}

pub async fn delete_node(state: &AppState, workload_id: Uuid) -> anyhow::Result<()> {
    remove_workload(state, workload_id)
        .await
        .map_err(|(code, _)| anyhow::anyhow!("node delete failed status={code}"))
}

pub async fn create_node(
    state: &AppState,
    service: &managed_services::Model,
    body: Value,
) -> anyhow::Result<()> {
    let created = call(state, Service::Scheduler, Method::POST, "/workloads", body).await?;
    let id = created_id(&created, "workload_id")?;
    let owned = Workloads::find_by_id(id)
        .one(&state.db_conn)
        .await?
        .is_some_and(|workload| workload.managed_service_id == Some(service.id));
    if owned {
        return Ok(());
    }
    delete_node(state, id).await?;
    anyhow::bail!("scheduler does not support managed services yet")
}
