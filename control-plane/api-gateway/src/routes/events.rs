use axum::{
    body::Bytes,
    extract::{Path, RawQuery, State},
    http::{HeaderMap, Method},
    response::Response,
    routing::{delete, get, post},
    Router,
};
use entity::{
    entities::{
        failover_events::{self, Entity as FailoverEvents},
        managed_services, workloads,
    },
    ManagedServices, Workloads,
};
use sea_orm::{ColumnTrait, DbErr, EntityTrait, QueryFilter, QuerySelect};
use serde_json::Value;
use std::collections::HashSet;
use uuid::Uuid;

use crate::{
    auth::{
        group_scope::{
            failed, read_listing, resource_group_access, scoped, scoped_ids, write_listing,
        },
        rbac::{CanManageSystem, CanViewAgents},
    },
    rbac_service::ResourceGroupAccess,
    routes::proxy::{proxy, with_query, ProxyError},
    service_client::Service,
    AppState,
};

async fn failover(
    state: &AppState,
    method: Method,
    path: &str,
    headers: &HeaderMap,
    body: Bytes,
) -> Result<Response, ProxyError> {
    proxy(
        state,
        Service::FailoverController,
        method,
        path,
        headers,
        body,
    )
    .await
}

fn uuid_of(value: &Value) -> Option<Uuid> {
    value.as_str()?.parse().ok()
}

fn affected_workloads(event: &Value) -> impl Iterator<Item = Uuid> + '_ {
    event["affected_workloads"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(uuid_of)
}

async fn service_events_in_scope(
    state: &AppState,
    events: &[Value],
    access: &ResourceGroupAccess,
) -> Result<HashSet<Uuid>, DbErr> {
    let services = scoped_ids::<ManagedServices>(
        managed_services::Column::Id,
        managed_services::Column::ResourceGroupId,
        access,
    );
    let ids = events.iter().filter_map(|event| uuid_of(&event["id"]));
    let visible = FailoverEvents::find()
        .select_only()
        .column(failover_events::Column::Id)
        .filter(failover_events::Column::Id.is_in(ids))
        .filter(failover_events::Column::ManagedServiceId.in_subquery(services))
        .into_tuple()
        .all(&state.db_conn)
        .await?;
    Ok(visible.into_iter().collect())
}

async fn workloads_in_scope(
    state: &AppState,
    events: &[Value],
    access: &ResourceGroupAccess,
) -> Result<HashSet<Uuid>, DbErr> {
    let ids: HashSet<Uuid> = events.iter().flat_map(affected_workloads).collect();
    let visible = scoped(
        Workloads::find()
            .select_only()
            .column(workloads::Column::Id),
        workloads::Column::ResourceGroupId,
        access,
    )
    .filter(workloads::Column::Id.is_in(ids))
    .into_tuple()
    .all(&state.db_conn)
    .await?;
    Ok(visible.into_iter().collect())
}

async fn visible_events(
    state: &AppState,
    mut events: Vec<Value>,
    access: &ResourceGroupAccess,
) -> Result<Vec<Value>, DbErr> {
    let service_events = service_events_in_scope(state, &events, access).await?;
    let workloads = workloads_in_scope(state, &events, access).await?;
    events.retain(|event| {
        !event["agent_id"].is_null()
            || uuid_of(&event["id"]).is_some_and(|id| service_events.contains(&id))
    });
    for event in &mut events {
        if let Some(affected) = event["affected_workloads"].as_array_mut() {
            affected.retain(|id| uuid_of(id).is_some_and(|id| workloads.contains(&id)));
        }
    }
    Ok(events)
}

async fn restrict_events(
    state: &AppState,
    user_id: Uuid,
    response: Response,
) -> Result<Response, ProxyError> {
    let access = resource_group_access(state, user_id).await?;
    if matches!(access, ResourceGroupAccess::All) || !response.status().is_success() {
        return Ok(response);
    }
    let (head, events) = read_listing(response).await?;
    let visible = visible_events(state, events, &access)
        .await
        .map_err(|error| {
            tracing::error!(error = %error, "failed to scope events");
            failed()
        })?;
    write_listing(head, &visible)
}

pub async fn list_events(
    CanViewAgents(claims): CanViewAgents,
    State(state): State<AppState>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Result<Response, ProxyError> {
    let path = with_query("/events", query);
    let response = failover(&state, Method::GET, &path, &headers, Bytes::new()).await?;
    restrict_events(&state, claims.user_id, response).await
}

pub async fn resolve_event(
    CanManageSystem(_claims): CanManageSystem,
    State(state): State<AppState>,
    Path(event_id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Response, ProxyError> {
    let path = format!("/events/{event_id}/resolve");
    failover(&state, Method::POST, &path, &headers, Bytes::new()).await
}

pub async fn resolve_events(
    CanManageSystem(_claims): CanManageSystem,
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ProxyError> {
    failover(&state, Method::POST, "/events/resolve", &headers, body).await
}

pub async fn set_maintenance(
    CanManageSystem(_claims): CanManageSystem,
    State(state): State<AppState>,
    Path(agent_id): Path<Uuid>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ProxyError> {
    let path = format!("/agents/{agent_id}/maintenance");
    failover(&state, Method::POST, &path, &headers, body).await
}

pub async fn clear_maintenance(
    CanManageSystem(_claims): CanManageSystem,
    State(state): State<AppState>,
    Path(agent_id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Response, ProxyError> {
    let path = format!("/agents/{agent_id}/maintenance");
    failover(&state, Method::DELETE, &path, &headers, Bytes::new()).await
}

pub fn events_routes() -> Router<AppState> {
    Router::new()
        .route("/events", get(list_events))
        .route("/events/resolve", post(resolve_events))
        .route("/events/{event_id}/resolve", post(resolve_event))
        .route("/agents/{agent_id}/maintenance", post(set_maintenance))
        .route("/agents/{agent_id}/maintenance", delete(clear_maintenance))
}
