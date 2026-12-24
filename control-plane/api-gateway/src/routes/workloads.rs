use axum::{
    body::Bytes,
    extract::{Path, RawQuery, State},
    http::{HeaderMap, Method, StatusCode},
    response::{Json, Response},
    routing::{delete, get, patch, post},
    Router,
};
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};
use serde_json::{json, Value};
use shared::env_secrets::VaultRef;
use shared::images::{
    configured_registry_endpoints, mentions_site_repository, uses_site_registry, SITE_IMAGE_HOST,
};
use uuid::Uuid;

use crate::{
    auth::group_scope::{ensure_body_group_in_scope, restrict_listing},
    auth::jwt::Claims,
    auth::rbac::{CanManageWorkloads, CanViewWorkloads},
    routes::proxy::{proxy, with_query, ProxyError},
    service_client::Service,
    site_service::SiteError,
    workload_secrets, AppState,
};

const RESERVED_IMAGE_HOST_MESSAGE: &str = "this image host is reserved for web apps";

fn references_site_images(body: &Value) -> bool {
    references_site_images_with(body, &configured_registry_endpoints())
}

fn references_site_images_with(body: &Value, endpoints: &[String]) -> bool {
    let image = body["image"].as_str().is_some_and(|image| {
        uses_site_registry(image) || mentions_site_repository(image, endpoints)
    });
    let compose = body["compose_yaml"].as_str().is_some_and(|yaml| {
        yaml.to_ascii_lowercase().contains(SITE_IMAGE_HOST)
            || mentions_site_repository(yaml, endpoints)
    });
    image || compose
}

fn reject_site_images(body: &Option<Value>) -> Result<(), (StatusCode, Json<Value>)> {
    if body.as_ref().is_some_and(references_site_images) {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": RESERVED_IMAGE_HOST_MESSAGE })),
        ));
    }
    Ok(())
}

const FOREIGN_GROUP_MESSAGE: &str = "images from another resource group's registry cannot be used";
const GROUP_MARKER: &str = "rg-";
const GROUP_ID_LENGTH: usize = 32;

fn group_references(text: &str) -> Vec<String> {
    let lowered = text.to_ascii_lowercase();
    lowered
        .match_indices(GROUP_MARKER)
        .filter_map(|(start, _)| {
            let id_start = start + GROUP_MARKER.len();
            let id = lowered.get(id_start..id_start + GROUP_ID_LENGTH)?;
            let is_id = id.chars().all(|c| c.is_ascii_hexdigit());
            let slash = lowered.get(id_start + GROUP_ID_LENGTH..)?.starts_with('/');
            (is_id && slash).then(|| id.to_string())
        })
        .collect()
}

fn references_foreign_group(body: &Value, own_group: Option<Uuid>) -> bool {
    let own = own_group.map(|id| id.simple().to_string());
    let texts = [body["image"].as_str(), body["compose_yaml"].as_str()];
    texts
        .into_iter()
        .flatten()
        .flat_map(group_references)
        .any(|id| own.as_deref() != Some(id.as_str()))
}

fn reject_foreign_group_images(
    body: &Option<Value>,
    own_group: Option<Uuid>,
) -> Result<(), (StatusCode, Json<Value>)> {
    if body
        .as_ref()
        .is_some_and(|body| references_foreign_group(body, own_group))
    {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": FOREIGN_GROUP_MESSAGE })),
        ));
    }
    Ok(())
}

pub(super) fn ensure_image_allowed(
    image: &str,
    group_id: Uuid,
) -> Result<(), (StatusCode, Json<Value>)> {
    let body = Some(json!({ "image": image }));
    reject_site_images(&body)?;
    reject_foreign_group_images(&body, Some(group_id))
}

async fn workload_group(state: &AppState, id: Uuid) -> Option<Uuid> {
    entity::workloads::Entity::find_by_id(id)
        .one(&state.db_conn)
        .await
        .ok()
        .flatten()
        .and_then(|workload| workload.resource_group_id)
}

async fn stack_group(state: &AppState, id: Uuid) -> Option<Uuid> {
    entity::workload_stacks::Entity::find_by_id(id)
        .one(&state.db_conn)
        .await
        .ok()
        .flatten()
        .map(|stack| stack.resource_group_id)
}

fn unavailable(message: &'static str) -> (StatusCode, Json<Value>) {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        Json(json!({ "error": message })),
    )
}

fn refs_of_rows(
    rows: Vec<entity::workloads::Model>,
) -> Result<Vec<VaultRef>, (StatusCode, Json<Value>)> {
    let mut references = Vec::new();
    for row in rows {
        let Some(stored) = row.env_vars else {
            continue;
        };
        let env = shared::env_secrets::open(&stored, &shared::env_secrets::workload_env(row.id))
            .map_err(|_| unavailable("stored environment could not be read"))?;
        references.extend(workload_secrets::refs_in_env(&env));
    }
    Ok(references)
}

async fn stored_refs(
    state: &AppState,
    column: entity::workloads::Column,
    id: Uuid,
) -> Result<Vec<VaultRef>, (StatusCode, Json<Value>)> {
    let rows = entity::workloads::Entity::find()
        .filter(column.eq(id))
        .all(&state.db_conn)
        .await
        .map_err(|_| unavailable("workload lookup failed"))?;
    refs_of_rows(rows)
}

async fn reject_invalid_secret_refs(
    state: &AppState,
    claims: &Claims,
    body: &Option<Value>,
    group: Option<Uuid>,
    stored: Vec<VaultRef>,
) -> Result<(), (StatusCode, Json<Value>)> {
    let mut references = Vec::new();
    if let Some(body) = body {
        workload_secrets::reject_malformed_refs(&body["env_vars"]).map_err(secret_ref_error)?;
        references.extend(workload_secrets::refs_in_env(&body["env_vars"]));
        if let Some(yaml) = body["compose_yaml"].as_str() {
            references.extend(workload_secrets::refs_in_yaml(yaml).map_err(secret_ref_error)?);
        }
    }
    let spec_change = body.as_ref().is_some_and(|body| {
        ["image", "env_vars", "ports", "compose_yaml"]
            .iter()
            .any(|field| !body[field].is_null())
    });
    workload_secrets::authorize(state, claims, group, &references, &stored, spec_change)
        .await
        .map_err(secret_ref_error)
}

pub(super) fn secret_ref_error(error: SiteError) -> (StatusCode, Json<Value>) {
    let status = match error {
        SiteError::Invalid(_) | SiteError::NotFound => StatusCode::BAD_REQUEST,
        SiteError::Forbidden => StatusCode::FORBIDDEN,
        _ => StatusCode::SERVICE_UNAVAILABLE,
    };
    if status == StatusCode::SERVICE_UNAVAILABLE {
        tracing::error!(error = %error, "secret reference check failed");
        return (status, Json(json!({ "error": "service unavailable" })));
    }
    (status, Json(json!({ "error": error.to_string() })))
}

fn body_group(body: &Option<Value>) -> Option<Uuid> {
    body.as_ref()?["resource_group_id"]
        .as_str()
        .and_then(|raw| Uuid::parse_str(raw).ok())
}

async fn scheduler(
    state: &AppState,
    method: Method,
    path: &str,
    headers: &HeaderMap,
    body: Bytes,
) -> Result<Response, ProxyError> {
    proxy(state, Service::Scheduler, method, path, headers, body).await
}

fn parsed(body: &Bytes) -> Option<Value> {
    serde_json::from_slice(body).ok()
}

async fn validate_new_spec(
    state: &AppState,
    claims: &Claims,
    body: &Bytes,
) -> Result<(), ProxyError> {
    let body = parsed(body);
    reject_site_images(&body)?;
    reject_foreign_group_images(&body, body_group(&body))?;
    reject_invalid_secret_refs(state, claims, &body, body_group(&body), Vec::new()).await
}

async fn validate_spec_update(
    state: &AppState,
    claims: &Claims,
    body: &Bytes,
    group: Option<Uuid>,
    column: entity::workloads::Column,
    id: Uuid,
) -> Result<(), ProxyError> {
    let body = parsed(body);
    reject_site_images(&body)?;
    reject_foreign_group_images(&body, group)?;
    let stored = stored_refs(state, column, id).await?;
    reject_invalid_secret_refs(state, claims, &body, group, stored).await
}

pub async fn create_workload(
    CanManageWorkloads(claims): CanManageWorkloads,
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ProxyError> {
    ensure_body_group_in_scope(&state, claims.user_id, &body).await?;
    validate_new_spec(&state, &claims, &body).await?;
    scheduler(&state, Method::POST, "/workloads", &headers, body).await
}

pub async fn list_workloads(
    CanViewWorkloads(claims): CanViewWorkloads,
    State(state): State<AppState>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Result<Response, ProxyError> {
    let path = with_query("/workloads", query);
    let response = scheduler(&state, Method::GET, &path, &headers, Bytes::new()).await?;
    restrict_listing(&state, claims.user_id, response).await
}

pub async fn list_workload_events(
    CanViewWorkloads(_claims): CanViewWorkloads,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Response, ProxyError> {
    let path = format!("/workloads/{id}/events");
    scheduler(&state, Method::GET, &path, &headers, Bytes::new()).await
}

pub async fn delete_workload(
    CanManageWorkloads(_claims): CanManageWorkloads,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Response, ProxyError> {
    let path = format!("/workloads/{id}");
    scheduler(&state, Method::DELETE, &path, &headers, Bytes::new()).await
}

pub async fn update_workload(
    CanManageWorkloads(claims): CanManageWorkloads,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ProxyError> {
    let group = workload_group(&state, id).await;
    let column = entity::workloads::Column::Id;
    validate_spec_update(&state, &claims, &body, group, column, id).await?;
    let path = format!("/workloads/{id}");
    scheduler(&state, Method::PATCH, &path, &headers, body).await
}

pub async fn stop_workload(
    CanManageWorkloads(_claims): CanManageWorkloads,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Response, ProxyError> {
    let path = format!("/workloads/{id}/stop");
    scheduler(&state, Method::POST, &path, &headers, Bytes::new()).await
}

pub async fn restart_workload(
    CanManageWorkloads(_claims): CanManageWorkloads,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Response, ProxyError> {
    let path = format!("/workloads/{id}/restart");
    scheduler(&state, Method::POST, &path, &headers, Bytes::new()).await
}

pub async fn create_stack(
    CanManageWorkloads(claims): CanManageWorkloads,
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ProxyError> {
    ensure_body_group_in_scope(&state, claims.user_id, &body).await?;
    validate_new_spec(&state, &claims, &body).await?;
    scheduler(&state, Method::POST, "/workload-stacks", &headers, body).await
}

pub async fn get_stack(
    CanViewWorkloads(_claims): CanViewWorkloads,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Response, ProxyError> {
    let path = format!("/workload-stacks/{id}");
    scheduler(&state, Method::GET, &path, &headers, Bytes::new()).await
}

pub async fn delete_stack(
    CanManageWorkloads(_claims): CanManageWorkloads,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Response, ProxyError> {
    let path = format!("/workload-stacks/{id}");
    scheduler(&state, Method::DELETE, &path, &headers, Bytes::new()).await
}

pub async fn stop_stack(
    CanManageWorkloads(_claims): CanManageWorkloads,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Response, ProxyError> {
    let path = format!("/workload-stacks/{id}/stop");
    scheduler(&state, Method::POST, &path, &headers, Bytes::new()).await
}

pub async fn restart_stack(
    CanManageWorkloads(_claims): CanManageWorkloads,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Response, ProxyError> {
    let path = format!("/workload-stacks/{id}/restart");
    scheduler(&state, Method::POST, &path, &headers, Bytes::new()).await
}

pub async fn redeploy_stack(
    CanManageWorkloads(claims): CanManageWorkloads,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ProxyError> {
    let group = stack_group(&state, id).await;
    let column = entity::workloads::Column::StackId;
    validate_spec_update(&state, &claims, &body, group, column, id).await?;
    let path = format!("/workload-stacks/{id}");
    scheduler(&state, Method::PATCH, &path, &headers, body).await
}

pub fn workloads_routes() -> Router<AppState> {
    Router::new()
        .route("/workloads", post(create_workload))
        .route("/workloads", get(list_workloads))
        .route("/workloads/{id}", delete(delete_workload))
        .route("/workloads/{id}", patch(update_workload))
        .route("/workloads/{id}/stop", post(stop_workload))
        .route("/workloads/{id}/restart", post(restart_workload))
        .route("/workloads/{id}/events", get(list_workload_events))
        .route("/workload-stacks", post(create_stack))
        .route("/workload-stacks/{id}", get(get_stack))
        .route("/workload-stacks/{id}", delete(delete_stack))
        .route("/workload-stacks/{id}/stop", post(stop_stack))
        .route("/workload-stacks/{id}/restart", post(restart_stack))
        .route("/workload-stacks/{id}", patch(redeploy_stack))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn site_image_hosts_are_rejected_in_images_and_compose_files() {
        assert!(references_site_images(
            &json!({ "image": "sites.csfx.invalid/x:1" })
        ));
        let compose = "services:\n  a:\n    image: Sites.CSFX.invalid/x:1\n";
        assert!(references_site_images(&json!({ "compose_yaml": compose })));
    }

    #[test]
    fn site_repositories_on_the_registry_endpoint_are_rejected() {
        let endpoints = vec!["10.0.0.5:5060".to_string()];
        let site = json!({ "image": "10.0.0.5:5060/00000000-0000-0000-0000-000000000000:abc" });
        assert!(references_site_images_with(&site, &endpoints));
        let own = json!({ "image": "10.0.0.5:5060/rg-abc/main/app:1" });
        assert!(!references_site_images_with(&own, &endpoints));
    }

    #[test]
    fn only_the_own_groups_registry_namespace_is_allowed() {
        let own = Uuid::from_u128(0xabc);
        let other = Uuid::from_u128(0xdef);
        let image = |group: Uuid| json!({ "image": format!("10.0.0.5:5060/rg-{}/main/app:1", group.simple()) });
        assert!(!references_foreign_group(&image(own), Some(own)));
        assert!(references_foreign_group(&image(other), Some(own)));
        assert!(references_foreign_group(&image(own), None));
        assert!(!references_foreign_group(
            &json!({ "image": "nginx:1" }),
            None
        ));
        let compose = format!(
            "services:\n  a:\n    image: host/rg-{}/x/app\n",
            other.simple()
        );
        assert!(references_foreign_group(
            &json!({ "compose_yaml": compose }),
            Some(own)
        ));
    }

    #[test]
    fn lookalike_names_are_not_group_references() {
        assert!(group_references("registry/rg-short/x").is_empty());
        assert!(group_references("rg-zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz/x").is_empty());
    }

    #[test]
    fn ordinary_workloads_pass() {
        assert!(!references_site_images(&json!({ "image": "nginx:1" })));
        assert!(!references_site_images(
            &json!({ "compose_yaml": "services: {}" })
        ));
        assert!(reject_site_images(&None).is_ok());
    }
}
