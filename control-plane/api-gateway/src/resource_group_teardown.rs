use anyhow::{bail, Context, Result};
use chrono::Utc;
use entity::{
    buckets, managed_services, volumes, workloads, Buckets, ManagedServices, Volumes, Workloads,
};
use reqwest::{Method, StatusCode};
use sea_orm::{
    sea_query::SimpleExpr, ColumnTrait, DbErr, EntityTrait, PaginatorTrait, QueryFilter,
    QuerySelect,
};
use uuid::Uuid;

use crate::{service_client::Service, vault_service, AppState};

async fn delete_through(
    state: &AppState,
    service: Service,
    path: String,
    resource_group_id: Uuid,
) -> Result<()> {
    let (status, _) = state
        .service_client
        .call_json(service, Method::DELETE, &path, None)
        .await
        .with_context(|| format!("delete {path} failed"))?;
    if status.is_success() || status == StatusCode::NOT_FOUND {
        tracing::info!(resource_group_id = %resource_group_id, path = %path, "contained resource deleted");
        return Ok(());
    }
    bail!("delete {path} failed status={status}")
}

async fn delete_all(
    state: &AppState,
    service: Service,
    resource_group_id: Uuid,
    ids: Vec<Uuid>,
    collection: &str,
) -> Result<()> {
    for id in ids {
        delete_through(
            state,
            service,
            format!("/{collection}/{id}"),
            resource_group_id,
        )
        .await?;
    }
    Ok(())
}

#[derive(Clone, Copy)]
pub enum Owner {
    ResourceGroup(Uuid),
    ManagedService { id: Uuid, resource_group_id: Uuid },
}

impl Owner {
    fn resource_group_id(self) -> Uuid {
        match self {
            Self::ResourceGroup(id) => id,
            Self::ManagedService {
                resource_group_id, ..
            } => resource_group_id,
        }
    }

    fn condition<C: ColumnTrait>(self, group: C, service: C) -> SimpleExpr {
        match self {
            Self::ResourceGroup(id) => group.eq(id),
            Self::ManagedService { id, .. } => service.eq(id),
        }
    }
}

async fn ids_of<E: EntityTrait>(
    state: &AppState,
    id_column: E::Column,
    condition: SimpleExpr,
) -> Result<Vec<Uuid>, DbErr> {
    E::find()
        .select_only()
        .column(id_column)
        .filter(condition)
        .into_tuple::<Uuid>()
        .all(&state.db_conn)
        .await
}

pub async fn remove_contained(state: &AppState, owner: Owner) -> Result<()> {
    let group = owner.resource_group_id();

    let condition = owner.condition(
        workloads::Column::ResourceGroupId,
        workloads::Column::ManagedServiceId,
    );
    let ids = ids_of::<Workloads>(state, workloads::Column::Id, condition).await?;
    delete_all(state, Service::Scheduler, group, ids, "workloads").await?;

    let condition = owner.condition(
        volumes::Column::ResourceGroupId,
        volumes::Column::ManagedServiceId,
    );
    let ids = ids_of::<Volumes>(state, volumes::Column::Id, condition).await?;
    delete_all(state, Service::VolumeManager, group, ids, "volumes").await?;

    let condition = owner.condition(
        buckets::Column::ResourceGroupId,
        buckets::Column::ManagedServiceId,
    );
    let ids = ids_of::<Buckets>(state, buckets::Column::Id, condition).await?;
    delete_all(state, Service::ObjectStorage, group, ids, "buckets").await
}

async fn ensure_no_reconcile_running(state: &AppState, resource_group_id: Uuid) -> Result<()> {
    let running = ManagedServices::find()
        .filter(managed_services::Column::ResourceGroupId.eq(resource_group_id))
        .filter(managed_services::Column::LockedUntil.gt(Utc::now().naive_utc()))
        .count(&state.db_conn)
        .await?;
    if running > 0 {
        bail!("a managed service of the group is still being reconciled");
    }
    Ok(())
}

pub async fn teardown(state: &AppState, resource_group_id: Uuid) -> Result<()> {
    ensure_no_reconcile_running(state, resource_group_id).await?;
    remove_contained(state, Owner::ResourceGroup(resource_group_id)).await?;
    vault_service::teardown_resource_group(state, resource_group_id).await?;
    Ok(())
}
