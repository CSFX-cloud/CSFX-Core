use axum::{
    body::{to_bytes, Body},
    extract::MatchedPath,
    http::{header, request::Parts, response, Method, StatusCode},
    response::{Json, Response},
};
use entity::{Buckets, Exports, ManagedServices, Networks, Volumes, WorkloadStacks, Workloads};
use sea_orm::{
    sea_query::SelectStatement, ColumnTrait, EntityTrait, QueryFilter, QuerySelect, QueryTrait,
    Select,
};
use serde::{de::DeserializeOwned, Deserialize};
use serde_json::{json, Value};
use std::future::Future;
use uuid::Uuid;

use crate::{
    auth::route_scope::{classify, RouteScope},
    export::manifest::Scope,
    rbac_service::{RbacService, ResourceGroupAccess},
    routes::proxy::ProxyError,
    AppState,
};

const MAX_LISTING_BYTES: usize = 64 * 1024 * 1024;
const MAX_CREATE_BODY_BYTES: usize = 4 * 1024 * 1024;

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

async fn group_of(
    state: &AppState,
    kind: &str,
    id: Uuid,
) -> Result<Option<Option<Uuid>>, StatusCode> {
    let db = &state.db_conn;
    let group = match kind {
        "workloads" => Workloads::find_by_id(id)
            .one(db)
            .await
            .map(|row| row.map(|workload| workload.resource_group_id)),
        "workload-stacks" => WorkloadStacks::find_by_id(id)
            .one(db)
            .await
            .map(|row| row.map(|stack| Some(stack.resource_group_id))),
        "volumes" => Volumes::find_by_id(id)
            .one(db)
            .await
            .map(|row| row.map(|volume| volume.resource_group_id)),
        "buckets" => Buckets::find_by_id(id)
            .one(db)
            .await
            .map(|row| row.map(|bucket| bucket.resource_group_id)),
        "networks" => Networks::find_by_id(id)
            .one(db)
            .await
            .map(|row| row.map(|network| network.resource_group_id)),
        _ => return Ok(Some(None)),
    };
    group.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

async fn export_scope_group(
    state: &AppState,
    scope_kind: &str,
    scope_id: Option<Uuid>,
) -> Result<Option<Uuid>, StatusCode> {
    let Some(id) = scope_id else {
        return Ok(None);
    };
    let kind = match scope_kind {
        "resource_group" => return Ok(Some(id)),
        "workload" => "workloads",
        "volume" => "volumes",
        "bucket" => "buckets",
        _ => return Ok(None),
    };
    Ok(group_of(state, kind, id).await?.flatten())
}

async fn export_group(state: &AppState, id: Uuid) -> Result<Option<Option<Uuid>>, StatusCode> {
    let export = Exports::find_by_id(id)
        .one(&state.db_conn)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    match export {
        Some(export) => export_scope_group(state, &export.scope_kind, export.scope_id)
            .await
            .map(Some),
        None => Ok(None),
    }
}

pub async fn ensure_route_in_scope(
    parts: &Parts,
    state: &AppState,
    access: &ResourceGroupAccess,
) -> Result<(), StatusCode> {
    let route = parts.extensions.get::<MatchedPath>();
    let kind = match route.and_then(|route| classify(route.as_str())) {
        Some(RouteScope::HandlerScoped | RouteScope::Global) => return Ok(()),
        Some(RouteScope::Group) => None,
        Some(RouteScope::Resource(kind)) => Some(kind),
        None => return Err(StatusCode::FORBIDDEN),
    };
    let id = segments(parts).get(1).copied().unwrap_or_default();
    let id = path_id(id)?.ok_or(StatusCode::BAD_REQUEST)?;
    let group = match kind {
        None => Some(Some(id)),
        Some("exports") => export_group(state, id).await?,
        Some(kind) => group_of(state, kind, id).await?,
    };
    match group {
        Some(group) if !group.is_some_and(|group| access.allows(group)) => {
            Err(StatusCode::FORBIDDEN)
        }
        _ => Ok(()),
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

fn parse_body<T: DeserializeOwned>(body: &[u8]) -> Option<T> {
    if body.len() > MAX_CREATE_BODY_BYTES {
        return None;
    }
    serde_json::from_slice(body).ok()
}

fn denied() -> ProxyError {
    (
        StatusCode::FORBIDDEN,
        Json(
            json!({ "error": "forbidden", "message": "this role has no access to that resource group" }),
        ),
    )
}

pub fn failed() -> ProxyError {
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
        access => match parse_body::<GroupBody>(body).and_then(|body| body.resource_group_id) {
            Some(group) if access.allows(group) => Ok(()),
            _ => Err(denied()),
        },
    }
}

async fn ensure_owner_in_scope(
    state: &AppState,
    user_id: Uuid,
    owner: impl Future<Output = Result<Option<Uuid>, StatusCode>>,
) -> Result<(), ProxyError> {
    let access = resource_group_access(state, user_id).await?;
    if matches!(access, ResourceGroupAccess::All) {
        return Ok(());
    }
    match owner.await.map_err(|_| failed())? {
        Some(group) if access.allows(group) => Ok(()),
        _ => Err(denied()),
    }
}

pub async fn ensure_export_in_scope(
    state: &AppState,
    user_id: Uuid,
    scope: &Scope,
) -> Result<(), ProxyError> {
    let owner = export_scope_group(state, scope.kind.as_str(), scope.id);
    ensure_owner_in_scope(state, user_id, owner).await
}

#[derive(Deserialize)]
struct MemberBody {
    workload_id: Uuid,
}

pub async fn ensure_body_workload_in_scope(
    state: &AppState,
    user_id: Uuid,
    body: &[u8],
) -> Result<(), ProxyError> {
    let owner = async {
        match parse_body::<MemberBody>(body) {
            Some(member) => Ok(group_of(state, "workloads", member.workload_id)
                .await?
                .flatten()),
            None => Ok(None),
        }
    };
    ensure_owner_in_scope(state, user_id, owner).await
}

pub fn scoped<E: EntityTrait>(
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

pub fn scoped_ids<E: EntityTrait>(
    id_column: E::Column,
    group_column: E::Column,
    access: &ResourceGroupAccess,
) -> SelectStatement {
    scoped(
        E::find().select_only().column(id_column),
        group_column,
        access,
    )
    .into_query()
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

pub async fn read_listing(response: Response) -> Result<(response::Parts, Vec<Value>), ProxyError> {
    let (head, body) = response.into_parts();
    let bytes = to_bytes(body, MAX_LISTING_BYTES)
        .await
        .map_err(|_| failed())?;
    match serde_json::from_slice(&bytes) {
        Ok(Value::Array(items)) => Ok((head, items)),
        _ => Err(denied()),
    }
}

pub fn write_listing(mut head: response::Parts, items: &[Value]) -> Result<Response, ProxyError> {
    let payload = serde_json::to_vec(items).map_err(|_| failed())?;
    head.headers.remove(header::CONTENT_LENGTH);
    Ok(Response::from_parts(head, Body::from(payload)))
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
    let (head, items) = read_listing(response).await?;
    write_listing(head, &visible_items(items, &access))
}

#[cfg(test)]
mod tests {
    use super::{
        guards_managed_child, parse_body, path_id, sets_reserved_field, visible_items, MemberBody,
        MAX_CREATE_BODY_BYTES,
    };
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
    fn oversized_bodies_are_not_parsed() {
        let id = Uuid::from_u128(5);
        let mut body = json!({ "workload_id": id }).to_string().into_bytes();
        assert_eq!(parse_body::<MemberBody>(&body).unwrap().workload_id, id);
        body.resize(MAX_CREATE_BODY_BYTES + 1, b' ');
        assert!(parse_body::<MemberBody>(&body).is_none());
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
