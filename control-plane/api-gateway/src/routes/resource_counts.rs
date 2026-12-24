use axum::{extract::State, http::StatusCode, response::Json, routing::get, Router};
use entity::entities::{buckets, resource_groups, volumes, workloads};
use sea_orm::{ColumnTrait, DbErr, EntityTrait, PaginatorTrait, QueryFilter, Select};
use serde::Serialize;

use crate::{
    auth::rbac::AuthenticatedUser,
    rbac_service::{RbacService, ResourceGroupAccess},
    AppState,
};

const VM_RUNTIME_CLASS: &str = "vm";

#[derive(Debug, Default, Serialize)]
struct ResourceCounts {
    resource_groups: u64,
    vms: u64,
    containers: u64,
    volumes: u64,
    buckets: u64,
}

fn scoped<E: EntityTrait>(
    query: Select<E>,
    group_column: E::Column,
    access: &ResourceGroupAccess,
) -> Select<E> {
    match access {
        ResourceGroupAccess::All => query,
        ResourceGroupAccess::Only(allowed) => {
            query.filter(group_column.is_in(allowed.iter().copied()))
        }
    }
}

async fn count<E>(state: &AppState, query: Select<E>) -> Result<u64, DbErr>
where
    E: EntityTrait,
    E::Model: Send + Sync,
{
    query.count(&state.db_conn).await
}

async fn visible_counts(
    state: &AppState,
    user: &AuthenticatedUser,
) -> Result<ResourceCounts, Box<dyn std::error::Error>> {
    let rbac = RbacService::new(state.db_conn.clone());
    let (user_id, org_id) = (user.0.user_id, state.default_org_id);
    let access = rbac.resource_group_access(user_id, org_id).await?;
    let may_view = |resource: &'static str| rbac.has_permission(user_id, org_id, resource, "view");
    let mut counts = ResourceCounts::default();
    if may_view("resource_groups").await? {
        let query = resource_groups::Entity::find()
            .filter(resource_groups::Column::OrganizationId.eq(org_id));
        counts.resource_groups =
            count(state, scoped(query, resource_groups::Column::Id, &access)).await?;
    }
    if may_view("workloads").await? {
        let query = scoped(
            workloads::Entity::find().filter(workloads::Column::ManagedServiceId.is_null()),
            workloads::Column::ResourceGroupId,
            &access,
        );
        let vms = query
            .clone()
            .filter(workloads::Column::RuntimeClass.eq(VM_RUNTIME_CLASS));
        counts.vms = count(state, vms).await?;
        counts.containers = count(state, query).await?.saturating_sub(counts.vms);
    }
    if may_view("volumes").await? {
        let query = volumes::Entity::find().filter(volumes::Column::ManagedServiceId.is_null());
        counts.volumes = count(
            state,
            scoped(query, volumes::Column::ResourceGroupId, &access),
        )
        .await?;
    }
    if may_view("buckets").await? {
        let query = buckets::Entity::find().filter(buckets::Column::ManagedServiceId.is_null());
        counts.buckets = count(
            state,
            scoped(query, buckets::Column::ResourceGroupId, &access),
        )
        .await?;
    }
    Ok(counts)
}

async fn get_resource_counts(
    user: AuthenticatedUser,
    State(state): State<AppState>,
) -> Result<Json<ResourceCounts>, StatusCode> {
    match visible_counts(&state, &user).await {
        Ok(counts) => Ok(Json(counts)),
        Err(error) => {
            tracing::error!(error = %error, "failed to count resources");
            Err(StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

pub fn routes() -> Router<AppState> {
    Router::new().route("/system/resource-counts", get(get_resource_counts))
}
