use axum::{
    body::{to_bytes, Body},
    http::{header, request::Parts, Method, StatusCode},
    response::{Json, Response},
};
use entity::{Buckets, ManagedServices, Volumes, WorkloadStacks, Workloads};
use sea_orm::EntityTrait;
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::{
    rbac_service::{RbacService, ResourceGroupAccess},
    routes::proxy::ProxyError,
    AppState,
};

const MAX_LISTING_BYTES: usize = 64 * 1024 * 1024;
const MAX_CREATE_BODY_BYTES: usize = 4 * 1024 * 1024;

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

fn path_id(segment: &str) -> Result<Option<Uuid>, StatusCode> {
    if segment.contains('%') {
        return Err(StatusCode::BAD_REQUEST);
    }
    Ok(segment.parse().ok())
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
        ["resource-groups", id, ..] => Ok(path_id(id)?.map(GroupScope::Group)),
        ["workloads" | "workload-stacks" | "volumes" | "buckets"] if creates => {
            Ok(Some(GroupScope::Creation))
        }
        [kind @ ("workloads" | "workload-stacks" | "volumes" | "buckets"), id, ..] => {
            let Some(id) = path_id(id)? else {
                return Ok(None);
            };
            Ok(group_of(state, kind, id).await?.map(GroupScope::Group))
        }
        _ => Ok(None),
    }
}

fn guards_managed_child<'a>(
    method: &Method,
    segments: &[&'a str],
) -> Option<(&'static str, &'a str)> {
    let reads = matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS);
    match *segments {
        ["resource-groups", _, "vaults", id, ..] => Some(("vaults", id)),
        ["workloads", id, ..] if !reads => Some(("workloads", id)),
        ["volumes", id, ..] if !reads => Some(("volumes", id)),
        ["buckets", id, ..] => Some(("buckets", id)),
        _ => None,
    }
}

async fn managed_service_of(
    state: &AppState,
    kind: &str,
    id: Uuid,
) -> Result<Option<Uuid>, StatusCode> {
    let db = &state.db_conn;
    let owner = match kind {
        "workloads" => Workloads::find_by_id(id)
            .one(db)
            .await
            .map(|row| row.and_then(|workload| workload.managed_service_id)),
        "volumes" => Volumes::find_by_id(id)
            .one(db)
            .await
            .map(|row| row.and_then(|volume| volume.managed_service_id)),
        "vaults" => ManagedServices::find_by_id(id)
            .one(db)
            .await
            .map(|row| row.map(|service| service.id)),
        _ => Buckets::find_by_id(id)
            .one(db)
            .await
            .map(|row| row.and_then(|bucket| bucket.managed_service_id)),
    };
    owner.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

pub async fn ensure_not_managed(parts: &Parts, state: &AppState) -> Result<(), StatusCode> {
    let Some((kind, id)) = guards_managed_child(&parts.method, &segments(parts)) else {
        return Ok(());
    };
    let Some(id) = path_id(id)? else {
        return Ok(());
    };
    match managed_service_of(state, kind, id).await? {
        Some(_) => Err(StatusCode::CONFLICT),
        None => Ok(()),
    }
}

#[derive(Deserialize)]
struct GroupBody {
    resource_group_id: Option<Uuid>,
}

fn sets_reserved_field(body: &[u8]) -> bool {
    serde_json::from_slice::<Value>(body).is_ok_and(|body| !body["managed_service_id"].is_null())
}

fn body_group_id(body: &[u8]) -> Option<Uuid> {
    if body.len() > MAX_CREATE_BODY_BYTES {
        return None;
    }
    serde_json::from_slice::<GroupBody>(body)
        .ok()?
        .resource_group_id
}

fn denied() -> ProxyError {
    (
        StatusCode::FORBIDDEN,
        Json(
            json!({ "error": "forbidden", "message": "this role has no access to that resource group" }),
        ),
    )
}

fn failed() -> ProxyError {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(json!({ "error": "permission check failed" })),
    )
}

pub async fn resource_group_access(
    state: &AppState,
    user_id: Uuid,
) -> Result<ResourceGroupAccess, ProxyError> {
    RbacService::new(state.db_conn.clone())
        .resource_group_access(user_id, state.default_org_id)
        .await
        .map_err(|_| failed())
}

pub async fn ensure_body_group_in_scope(
    state: &AppState,
    user_id: Uuid,
    body: &[u8],
) -> Result<(), ProxyError> {
    if sets_reserved_field(body) {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "managed_service_id is reserved" })),
        ));
    }
    match resource_group_access(state, user_id).await? {
        ResourceGroupAccess::All => Ok(()),
        access => match body_group_id(body) {
            Some(group) if access.allows(group) => Ok(()),
            _ => Err(denied()),
        },
    }
}

fn visible_items(items: Vec<Value>, access: &ResourceGroupAccess) -> Vec<Value> {
    if matches!(access, ResourceGroupAccess::All) {
        return items;
    }
    items
        .into_iter()
        .filter(|item| {
            item.get("resource_group_id")
                .and_then(Value::as_str)
                .and_then(|raw| raw.parse().ok())
                .is_some_and(|group| access.allows(group))
        })
        .collect()
}

pub async fn restrict_listing(
    state: &AppState,
    user_id: Uuid,
    response: Response,
) -> Result<Response, ProxyError> {
    let access = resource_group_access(state, user_id).await?;
    if matches!(access, ResourceGroupAccess::All) || !response.status().is_success() {
        return Ok(response);
    }
    let (mut head, body) = response.into_parts();
    let bytes = to_bytes(body, MAX_LISTING_BYTES)
        .await
        .map_err(|_| failed())?;
    let Ok(Value::Array(items)) = serde_json::from_slice::<Value>(&bytes) else {
        return Err(denied());
    };
    let visible = visible_items(items, &access);
    let payload = serde_json::to_vec(&visible).map_err(|_| failed())?;
    head.headers.remove(header::CONTENT_LENGTH);
    Ok(Response::from_parts(head, Body::from(payload)))
}

#[cfg(test)]
mod tests {
    use super::{guards_managed_child, path_id, sets_reserved_field, visible_items};
    use crate::rbac_service::ResourceGroupAccess;
    use axum::http::Method;
    use serde_json::json;
    use std::{collections::HashSet, sync::Arc};
    use uuid::Uuid;

    #[test]
    fn mutating_a_managed_child_is_guarded_but_reading_a_workload_is_not() {
        let id = Uuid::from_u128(5).to_string();
        let guarded =
            |method: Method, kind: &str| guards_managed_child(&method, &[kind, &id]).is_some();
        assert!(guarded(Method::DELETE, "workloads"));
        assert!(guarded(Method::PATCH, "volumes"));
        assert!(guarded(Method::GET, "buckets"));
        assert!(!guarded(Method::GET, "workloads"));
        assert!(!guarded(Method::DELETE, "networks"));
    }

    #[test]
    fn encoded_ids_are_refused_instead_of_skipping_the_scope_check() {
        let id = Uuid::from_u128(5).to_string();
        assert_eq!(path_id(&id).unwrap(), Some(Uuid::from_u128(5)));
        assert!(path_id(&id.replace('-', "%2D")).is_err());
        assert_eq!(path_id("suggest-cidr").unwrap(), None);
    }

    #[test]
    fn user_bodies_cannot_claim_a_managed_service() {
        assert!(sets_reserved_field(br#"{"managed_service_id":"x"}"#));
        assert!(!sets_reserved_field(br#"{"managed_service_id":null}"#));
        assert!(!sets_reserved_field(br#"{"name":"web"}"#));
    }

    #[test]
    fn restricted_listings_keep_only_allowed_groups() {
        let allowed = Uuid::new_v4();
        let other = Uuid::new_v4();
        let items = vec![
            json!({ "id": 1, "resource_group_id": allowed }),
            json!({ "id": 2, "resource_group_id": other }),
            json!({ "id": 3, "resource_group_id": null }),
            json!({ "id": 4 }),
        ];
        let access = ResourceGroupAccess::Only(Arc::new(HashSet::from([allowed])));
        let kept = visible_items(items.clone(), &access);
        assert_eq!(kept, vec![items[0].clone()]);
        assert_eq!(
            visible_items(items.clone(), &ResourceGroupAccess::All).len(),
            4
        );
    }
}
