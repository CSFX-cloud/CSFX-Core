use axum::{
    extract::{Path, State},
    http::{header, StatusCode},
    response::{IntoResponse, Json, Response},
    routing::{delete, get},
    Router,
};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use chrono::Utc;
use entity::{entities::resource_group_site_links, ResourceGroupSiteLinks, ResourceGroups};
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, QueryFilter, QueryOrder,
};
use serde::{Deserialize, Serialize};
use shared::validate::is_dns_label;
use uuid::Uuid;

use super::resource_group_network::{
    ensure_no_node_address_inside, ensure_tenant_range, parse_cidr, select_gateway,
    MGMT_TUNNEL_CIDR,
};
use super::resource_groups::{db_error, error, load_group, ApiError};
use crate::{
    auth::rbac::{CanManageResourceGroups, CanViewResourceGroups},
    AppState,
};

const MAX_REMOTE_CIDRS: usize = 16;
const WG_KEY_BYTES: usize = 32;

#[derive(Deserialize)]
pub struct CreateSiteLinkRequest {
    name: String,
    remote_public_key: String,
    remote_endpoint: Option<String>,
    remote_cidrs: Vec<String>,
}

#[derive(Serialize)]
pub struct SiteLinkResponse {
    id: Uuid,
    name: String,
    remote_public_key: String,
    remote_endpoint: Option<String>,
    remote_cidrs: Vec<String>,
    created_at: chrono::NaiveDateTime,
}

impl From<resource_group_site_links::Model> for SiteLinkResponse {
    fn from(link: resource_group_site_links::Model) -> Self {
        Self {
            id: link.id,
            name: link.name,
            remote_public_key: link.remote_public_key,
            remote_endpoint: link.remote_endpoint,
            remote_cidrs: split_cidrs(&link.remote_cidrs),
            created_at: link.created_at,
        }
    }
}

pub(super) fn split_cidrs(joined: &str) -> Vec<String> {
    joined
        .split(',')
        .filter(|cidr| !cidr.is_empty())
        .map(str::to_string)
        .collect()
}

fn bad_request(message: impl Into<String>) -> ApiError {
    error(StatusCode::BAD_REQUEST, message)
}

fn validate_public_key(key: &str) -> Result<(), ApiError> {
    match B64.decode(key) {
        Ok(bytes) if bytes.len() == WG_KEY_BYTES => Ok(()),
        _ => Err(bad_request(
            "remote public key must be a base64 WireGuard key",
        )),
    }
}

fn validate_endpoint(endpoint: &str) -> Result<(), ApiError> {
    let valid = endpoint.rsplit_once(':').is_some_and(|(host, port)| {
        !host.is_empty() && !host.contains(char::is_whitespace) && port.parse::<u16>().is_ok()
    });
    match valid {
        true => Ok(()),
        false => Err(bad_request("remote endpoint must be host:port")),
    }
}

async fn taken_ranges(state: &AppState) -> Result<Vec<String>, ApiError> {
    let groups = ResourceGroups::find()
        .all(&state.db_conn)
        .await
        .map_err(db_error("failed to list resource groups"))?;
    let links = ResourceGroupSiteLinks::find()
        .all(&state.db_conn)
        .await
        .map_err(db_error("failed to list site links"))?;
    Ok(groups
        .into_iter()
        .map(|group| group.internal_cidr)
        .chain(
            links
                .into_iter()
                .flat_map(|link| split_cidrs(&link.remote_cidrs)),
        )
        .collect())
}

async fn validate_remote_cidrs(state: &AppState, cidrs: &[String]) -> Result<(), ApiError> {
    if cidrs.is_empty() || cidrs.len() > MAX_REMOTE_CIDRS {
        return Err(bad_request(format!(
            "provide between 1 and {MAX_REMOTE_CIDRS} remote networks"
        )));
    }
    let taken: Vec<_> = taken_ranges(state)
        .await?
        .iter()
        .filter_map(|raw| parse_cidr(raw))
        .collect();
    for (index, raw) in cidrs.iter().enumerate() {
        let parsed = parse_cidr(raw).ok_or_else(|| bad_request(format!("invalid CIDR {raw}")))?;
        ensure_tenant_range(&parsed, raw)?;
        let overlaps = MGMT_TUNNEL_CIDR.overlaps(&parsed)
            || taken.iter().any(|range| range.overlaps(&parsed))
            || cidrs[..index]
                .iter()
                .filter_map(|earlier| parse_cidr(earlier))
                .any(|earlier| earlier.overlaps(&parsed));
        if overlaps {
            return Err(error(
                StatusCode::CONFLICT,
                format!("CIDR {raw} overlaps an existing network"),
            ));
        }
        ensure_no_node_address_inside(state, &parsed, raw).await?;
    }
    Ok(())
}

pub async fn list_site_links(
    CanViewResourceGroups(_claims): CanViewResourceGroups,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<SiteLinkResponse>>, ApiError> {
    load_group(&state, id).await?;
    let links = ResourceGroupSiteLinks::find()
        .filter(resource_group_site_links::Column::ResourceGroupId.eq(id))
        .order_by_asc(resource_group_site_links::Column::CreatedAt)
        .all(&state.db_conn)
        .await
        .map_err(db_error("failed to list site links"))?;
    Ok(Json(links.into_iter().map(Into::into).collect()))
}

pub async fn create_site_link(
    CanManageResourceGroups(_claims): CanManageResourceGroups,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(request): Json<CreateSiteLinkRequest>,
) -> Result<(StatusCode, Json<SiteLinkResponse>), ApiError> {
    load_group(&state, id).await?;
    let name = request.name.trim().to_string();
    if !is_dns_label(&name, false) {
        return Err(bad_request("name must be a DNS label"));
    }
    let remote_public_key = request.remote_public_key.trim().to_string();
    validate_public_key(&remote_public_key)?;
    let remote_endpoint = request
        .remote_endpoint
        .map(|endpoint| endpoint.trim().to_string())
        .filter(|endpoint| !endpoint.is_empty());
    if let Some(endpoint) = &remote_endpoint {
        validate_endpoint(endpoint)?;
    }
    let remote_cidrs: Vec<String> = request
        .remote_cidrs
        .iter()
        .map(|cidr| cidr.trim().to_string())
        .collect();
    validate_remote_cidrs(&state, &remote_cidrs).await?;

    let link = resource_group_site_links::ActiveModel {
        id: Set(Uuid::new_v4()),
        resource_group_id: Set(id),
        name: Set(name),
        remote_public_key: Set(remote_public_key),
        remote_endpoint: Set(remote_endpoint),
        remote_cidrs: Set(remote_cidrs.join(",")),
        created_at: Set(Utc::now().naive_utc()),
    }
    .insert(&state.db_conn)
    .await
    .map_err(|cause| match cause.to_string().contains("duplicate key") {
        true => error(StatusCode::CONFLICT, "name or public key already in use"),
        false => db_error("failed to store site link")(cause),
    })?;
    Ok((StatusCode::CREATED, Json(link.into())))
}

pub async fn site_link_config(
    CanManageResourceGroups(_claims): CanManageResourceGroups,
    State(state): State<AppState>,
    Path((id, link_id)): Path<(Uuid, Uuid)>,
) -> Result<Response, ApiError> {
    let group = load_group(&state, id).await?;
    let link = ResourceGroupSiteLinks::find_by_id(link_id)
        .filter(resource_group_site_links::Column::ResourceGroupId.eq(id))
        .one(&state.db_conn)
        .await
        .map_err(db_error("failed to load site link"))?
        .ok_or_else(|| error(StatusCode::NOT_FOUND, "site link not found"))?;
    let gateway = select_gateway(&state.db_conn, id).await?;
    let config = format!(
        "# csfx site-to-site peer for resource group {group}, link {link}\n[Peer]\nPublicKey = {key}\nEndpoint = {endpoint}\nAllowedIPs = {cidr}\nPersistentKeepalive = 25\n",
        group = group.name,
        link = link.name,
        key = gateway.public_key,
        endpoint = gateway.endpoint,
        cidr = group.internal_cidr,
    );
    Ok((
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
        config,
    )
        .into_response())
}

pub async fn delete_site_link(
    CanManageResourceGroups(_claims): CanManageResourceGroups,
    State(state): State<AppState>,
    Path((id, link_id)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    let result = ResourceGroupSiteLinks::delete_many()
        .filter(resource_group_site_links::Column::Id.eq(link_id))
        .filter(resource_group_site_links::Column::ResourceGroupId.eq(id))
        .exec(&state.db_conn)
        .await
        .map_err(db_error("failed to delete site link"))?;
    if result.rows_affected == 0 {
        return Err(error(StatusCode::NOT_FOUND, "site link not found"));
    }
    Ok(StatusCode::NO_CONTENT)
}

pub fn resource_group_site_link_routes() -> Router<AppState> {
    Router::new()
        .route(
            "/resource-groups/{id}/site-links",
            get(list_site_links).post(create_site_link),
        )
        .route(
            "/resource-groups/{id}/site-links/{link_id}",
            delete(delete_site_link),
        )
        .route(
            "/resource-groups/{id}/site-links/{link_id}/config",
            get(site_link_config),
        )
}
