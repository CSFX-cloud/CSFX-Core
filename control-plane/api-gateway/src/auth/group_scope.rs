use axum::{
    http::{request::Parts, Method, StatusCode},
    response::Json,
};
use entity::{Buckets, Volumes, WorkloadStacks, Workloads};
use sea_orm::EntityTrait;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::{rbac_service::RbacService, routes::proxy::ProxyError, AppState};

pub enum GroupScope {
    Group(Uuid),
    Creation,
    Listing,
}

fn segments(parts: &Parts) -> Vec<&str> {
    let path = parts.uri.path();
    path.strip_prefix("/api")
        .unwrap_or(path)
        .trim_matches('/')
        .split('/')
        .collect()
}

async fn group_of(state: &AppState, kind: &str, id: Uuid) -> Result<Option<Uuid>, StatusCode> {
    let db = &state.db_conn;
    let group = match kind {
        "workloads" => Workloads::find_by_id(id)
            .one(db)
            .await
            .map(|row| row.and_then(|workload| workload.resource_group_id)),
        "workload-stacks" => WorkloadStacks::find_by_id(id)
            .one(db)
            .await
            .map(|row| row.map(|stack| stack.resource_group_id)),
        "volumes" => Volumes::find_by_id(id)
            .one(db)
            .await
            .map(|row| row.and_then(|volume| volume.resource_group_id)),
        "buckets" => Buckets::find_by_id(id)
            .one(db)
            .await
            .map(|row| row.and_then(|bucket| bucket.resource_group_id)),
        _ => return Ok(None),
    };
    group.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

pub async fn resolve(parts: &Parts, state: &AppState) -> Result<Option<GroupScope>, StatusCode> {
    let segments = segments(parts);
    let creates = parts.method == Method::POST;
    match segments.as_slice() {
        ["resource-groups"] if parts.method == Method::GET => Ok(Some(GroupScope::Listing)),
        ["resource-groups", id, ..] => Ok(id.parse().ok().map(GroupScope::Group)),
        ["workloads" | "workload-stacks" | "volumes" | "buckets"] if creates => {
            Ok(Some(GroupScope::Creation))
        }
        [kind @ ("workloads" | "workload-stacks" | "volumes" | "buckets"), id, ..] => {
            let Ok(id) = id.parse() else { return Ok(None) };
            Ok(group_of(state, kind, id).await?.map(GroupScope::Group))
        }
        _ => Ok(None),
    }
}

pub fn body_group_id(body: &[u8]) -> Option<Uuid> {
    serde_json::from_slice::<Value>(body)
        .ok()?
        .get("resource_group_id")?
        .as_str()?
        .parse()
        .ok()
}

pub async fn ensure_allowed_in_body_group(
    state: &AppState,
    user_id: Uuid,
    body: &[u8],
    resource: &str,
    action: &str,
) -> Result<(), ProxyError> {
    let denied = || {
        (
            StatusCode::FORBIDDEN,
            Json(
                json!({ "error": "forbidden", "message": "missing permission for this resource group" }),
            ),
        )
    };
    let rbac = RbacService::new(state.db_conn.clone());
    let failed = |_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": "permission check failed" })),
        )
    };
    if rbac
        .has_permission(user_id, state.default_org_id, resource, action)
        .await
        .map_err(failed)?
    {
        return Ok(());
    }
    let group = body_group_id(body).ok_or_else(denied)?;
    match rbac
        .has_group_permission(user_id, group, resource, action)
        .await
        .map_err(failed)?
    {
        true => Ok(()),
        false => Err(denied()),
    }
}
