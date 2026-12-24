use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::Json,
    routing::{delete, get},
    Router,
};
use chrono::Utc;
use entity::{
    entities::{resource_group_vpn_peers, services, workloads},
    ResourceGroupVpnPeers, Services, Workloads,
};
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, DbConn, DbErr, EntityTrait, PaginatorTrait,
    QueryFilter, QueryOrder, SqlErr,
};
use serde::{Deserialize, Serialize};
use shared::validate::is_dns_label;
use shared::workload_status::ACTIVE_STATUSES;
use std::collections::HashSet;
use uuid::Uuid;

use super::resource_group_network::highest_free_address;
use super::resource_groups::{db_error, error, load_group, ApiError};
use crate::{
    auth::rbac::{CanManageResourceGroups, CanViewResourceGroups},
    AppState,
};

const MAX_PORTS: usize = 10;
const MAX_SERVICES_PER_GROUP: u64 = 50;
const MAX_SELECTOR_LENGTH: usize = 255;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServicePort {
    pub port: u16,
    pub target_port: u16,
}

#[derive(Debug, Deserialize)]
pub struct CreateServiceRequest {
    pub name: String,
    pub selector: String,
    pub ports: Vec<ServicePort>,
    pub health_path: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ServiceEndpoint {
    pub name: String,
    pub vip: String,
    pub ports: Vec<ServicePort>,
    pub health_path: Option<String>,
    pub backends: Vec<String>,
}

pub fn validate(request: &CreateServiceRequest) -> Result<(), &'static str> {
    if !is_dns_label(&request.name, false) {
        return Err("name must be a lowercase dns label");
    }
    if request.selector.is_empty() || request.selector.len() > MAX_SELECTOR_LENGTH {
        return Err("selector must be between 1 and 255 characters");
    }
    if request.ports.is_empty() || request.ports.len() > MAX_PORTS {
        return Err("a service needs between 1 and 10 ports");
    }
    let mut listeners = HashSet::new();
    let unique = request
        .ports
        .iter()
        .all(|port| port.port != 0 && port.target_port != 0 && listeners.insert(port.port));
    if !unique {
        return Err("ports must be unique and not zero");
    }
    let path = request.health_path.as_deref().unwrap_or("/");
    if !path.starts_with('/') || path.len() > MAX_SELECTOR_LENGTH || !path.is_ascii() {
        return Err("health path must be an absolute ascii path");
    }
    if path.chars().any(|c| c.is_ascii_control() || c == ' ') {
        return Err("health path must not contain spaces or control characters");
    }
    Ok(())
}

pub(super) async fn group_vips(db: &DbConn, group_id: Uuid) -> Result<Vec<String>, DbErr> {
    Ok(Services::find()
        .filter(services::Column::ResourceGroupId.eq(group_id))
        .all(db)
        .await?
        .into_iter()
        .map(|service| service.vip)
        .collect())
}

async fn taken_addresses(db: &DbConn, group_id: Uuid) -> Result<Vec<String>, DbErr> {
    let mut taken = group_vips(db, group_id).await?;
    taken.extend(
        ResourceGroupVpnPeers::find()
            .filter(resource_group_vpn_peers::Column::ResourceGroupId.eq(group_id))
            .all(db)
            .await?
            .into_iter()
            .map(|peer| peer.client_tunnel_ip),
    );
    taken.extend(
        Workloads::find()
            .filter(workloads::Column::ResourceGroupId.eq(group_id))
            .filter(workloads::Column::GuestIp.is_not_null())
            .all(db)
            .await?
            .into_iter()
            .filter_map(|workload| workload.guest_ip),
    );
    Ok(taken)
}

pub async fn create_in_group(
    db: &DbConn,
    group_id: Uuid,
    cidr: &str,
    request: CreateServiceRequest,
    managed_service_id: Option<Uuid>,
) -> Result<services::Model, ApiError> {
    validate(&request).map_err(|message| error(StatusCode::BAD_REQUEST, message))?;
    let taken = taken_addresses(db, group_id)
        .await
        .map_err(db_error("failed to list taken addresses"))?;
    let vip = highest_free_address(cidr, &taken).ok_or_else(|| {
        error(
            StatusCode::CONFLICT,
            "no free address in resource group cidr",
        )
    })?;
    let existing = Services::find()
        .filter(services::Column::ResourceGroupId.eq(group_id))
        .count(db)
        .await
        .map_err(db_error("failed to count services"))?;
    if existing >= MAX_SERVICES_PER_GROUP {
        return Err(error(
            StatusCode::CONFLICT,
            "resource group has too many services",
        ));
    }
    let ports = serde_json::to_value(&request.ports)
        .map_err(|_| error(StatusCode::BAD_REQUEST, "invalid ports"))?;
    services::ActiveModel {
        id: Set(Uuid::new_v4()),
        resource_group_id: Set(group_id),
        name: Set(request.name),
        vip: Set(vip),
        selector: Set(request.selector),
        ports: Set(ports),
        health_path: Set(request.health_path),
        managed_service_id: Set(managed_service_id),
        created_at: Set(Utc::now().naive_utc()),
    }
    .insert(db)
    .await
    .map_err(|cause| match cause.sql_err() {
        Some(SqlErr::UniqueConstraintViolation(_)) => {
            error(StatusCode::CONFLICT, "service name or address is taken")
        }
        _ => db_error("failed to store service")(cause),
    })
}

async fn list_services(
    CanViewResourceGroups(_claims): CanViewResourceGroups,
    State(state): State<AppState>,
    Path(group_id): Path<Uuid>,
) -> Result<Json<Vec<services::Model>>, ApiError> {
    load_group(&state, group_id).await?;
    Services::find()
        .filter(services::Column::ResourceGroupId.eq(group_id))
        .order_by_asc(services::Column::Name)
        .all(&state.db_conn)
        .await
        .map(Json)
        .map_err(db_error("failed to list services"))
}

async fn create_service(
    CanManageResourceGroups(claims): CanManageResourceGroups,
    State(state): State<AppState>,
    Path(group_id): Path<Uuid>,
    Json(request): Json<CreateServiceRequest>,
) -> Result<(StatusCode, Json<services::Model>), ApiError> {
    let group = load_group(&state, group_id).await?;
    let service = create_in_group(
        &state.db_conn,
        group_id,
        &group.internal_cidr,
        request,
        None,
    )
    .await?;
    tracing::info!(user_id = %claims.user_id, service_id = %service.id, "service created");
    Ok((StatusCode::CREATED, Json(service)))
}

async fn delete_service(
    CanManageResourceGroups(claims): CanManageResourceGroups,
    State(state): State<AppState>,
    Path((group_id, service_id)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    load_group(&state, group_id).await?;
    let service = Services::find_by_id(service_id)
        .filter(services::Column::ResourceGroupId.eq(group_id))
        .one(&state.db_conn)
        .await
        .map_err(db_error("failed to find service"))?
        .ok_or_else(|| error(StatusCode::NOT_FOUND, "service not found"))?;
    if service.managed_service_id.is_some() {
        return Err(error(
            StatusCode::CONFLICT,
            "service belongs to a managed service",
        ));
    }
    Services::delete_by_id(service_id)
        .exec(&state.db_conn)
        .await
        .map_err(db_error("failed to delete service"))?;
    tracing::info!(user_id = %claims.user_id, service_id = %service_id, "service deleted");
    Ok(StatusCode::NO_CONTENT)
}

pub fn endpoint_of(
    service: services::Model,
    members: &[workloads::Model],
) -> Option<ServiceEndpoint> {
    let mut backends: Vec<String> = members
        .iter()
        .filter(|member| {
            [&member.spread_key, &member.service_name]
                .into_iter()
                .any(|key| key.as_deref() == Some(service.selector.as_str()))
        })
        .filter(|member| {
            service.managed_service_id.is_none()
                || member.managed_service_id == service.managed_service_id
        })
        .filter_map(|member| member.guest_ip.clone())
        .collect();
    backends.sort();
    Some(ServiceEndpoint {
        name: service.name,
        vip: service.vip,
        ports: serde_json::from_value(service.ports).ok()?,
        health_path: service.health_path,
        backends,
    })
}

async fn list_service_endpoints(
    _agent: crate::auth::agent::AgentApiKey,
    State(state): State<AppState>,
    Path(group_id): Path<Uuid>,
) -> Result<Json<Vec<ServiceEndpoint>>, ApiError> {
    let found = Services::find()
        .filter(services::Column::ResourceGroupId.eq(group_id))
        .all(&state.agent_db)
        .await
        .map_err(db_error("failed to list services"))?;
    if found.is_empty() {
        return Ok(Json(Vec::new()));
    }
    let members = Workloads::find()
        .filter(workloads::Column::ResourceGroupId.eq(group_id))
        .filter(workloads::Column::AssignedAgentId.is_not_null())
        .filter(workloads::Column::DesiredState.ne("stopped"))
        .filter(workloads::Column::Status.is_in(ACTIVE_STATUSES))
        .all(&state.agent_db)
        .await
        .map_err(db_error("failed to list service members"))?;
    Ok(Json(
        found
            .into_iter()
            .filter_map(|service| endpoint_of(service, &members))
            .collect(),
    ))
}

pub fn service_routes() -> Router<AppState> {
    Router::new()
        .route(
            "/resource-groups/{id}/services",
            get(list_services).post(create_service),
        )
        .route(
            "/resource-groups/{id}/services/{service_id}",
            delete(delete_service),
        )
}

pub fn service_agent_routes() -> Router<AppState> {
    Router::new().route(
        "/resource-groups/{id}/service-endpoints",
        get(list_service_endpoints),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(ports: &[(u16, u16)]) -> CreateServiceRequest {
        CreateServiceRequest {
            name: "api".into(),
            selector: "api".into(),
            ports: ports
                .iter()
                .map(|&(port, target_port)| ServicePort { port, target_port })
                .collect(),
            health_path: None,
        }
    }

    #[test]
    fn listeners_must_be_unique_and_non_zero() {
        assert!(validate(&request(&[(80, 8080), (443, 8443)])).is_ok());
        for invalid in [&[][..], &[(0, 1)], &[(1, 0)], &[(80, 1), (80, 2)]] {
            assert!(validate(&request(invalid)).is_err(), "{invalid:?}");
        }
    }

    #[test]
    fn health_paths_cannot_inject_request_lines() {
        let mut hostile = request(&[(80, 80)]);
        hostile.health_path = Some("/ok HTTP/1.1\r\nx: y".into());
        assert!(validate(&hostile).is_err());
        hostile.health_path = Some("healthz".into());
        assert!(validate(&hostile).is_err());
        hostile.health_path = Some("/healthz".into());
        assert!(validate(&hostile).is_ok());
    }
}
