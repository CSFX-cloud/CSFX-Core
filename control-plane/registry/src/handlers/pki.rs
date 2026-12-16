use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::Json,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    handlers::{api_error, ApiError},
    models::certificate::{
        AgentEndpointResponse, CrlResponse, IssueCertificateRequest, IssueCertificateResponse,
        RevokeCertificateRequest, RotateCertificateRequest,
    },
    server::AppState,
    services::attestation::AttestationRejected,
};

fn issuance_failed(error: anyhow::Error) -> ApiError {
    let status = if error.downcast_ref::<AttestationRejected>().is_some() {
        StatusCode::FORBIDDEN
    } else {
        StatusCode::INTERNAL_SERVER_ERROR
    };
    api_error(status, format!("Failed to issue certificate: {error}"))
}

pub async fn issue_certificate(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(agent_id): Path<Uuid>,
    Json(request): Json<IssueCertificateRequest>,
) -> Result<Json<IssueCertificateResponse>, ApiError> {
    let api_key = headers
        .get("X-API-Key")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| api_error(StatusCode::UNAUTHORIZED, "Missing X-API-Key header"))?;

    let validated_id = state
        .api_key_manager
        .validate_key(api_key)
        .await
        .map_err(|e| api_error(e.status(), format!("Invalid API key: {}", e)))?;

    if validated_id != agent_id {
        return Err(api_error(StatusCode::FORBIDDEN, "Agent ID mismatch"));
    }

    let holds_valid_certificate = state
        .pki_service
        .holds_valid_certificate(agent_id)
        .await
        .map_err(|e| api_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    if holds_valid_certificate {
        return Err(api_error(
            StatusCode::CONFLICT,
            "Agent holds a valid certificate, rotate it over mutual TLS",
        ));
    }

    let issued = state
        .pki_service
        .issue_certificate(agent_id, &request.csr_pem, request.attestation.as_ref())
        .await
        .map_err(issuance_failed)?;

    Ok(Json(IssueCertificateResponse {
        certificate_pem: issued.certificate_pem,
        ca_cert_pem: state.pki_service.ca_cert_pem(),
        serial_number: issued.serial_number,
        expires_at: issued.expires_at.to_rfc3339(),
    }))
}

pub async fn rotate_certificate(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(agent_id): Path<Uuid>,
    Json(request): Json<RotateCertificateRequest>,
) -> Result<Json<IssueCertificateResponse>, ApiError> {
    let api_key = headers
        .get("X-API-Key")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| api_error(StatusCode::UNAUTHORIZED, "Missing X-API-Key header"))?;

    let validated_id = state
        .api_key_manager
        .validate_key(api_key)
        .await
        .map_err(|e| api_error(e.status(), format!("Invalid API key: {}", e)))?;

    if validated_id != agent_id {
        return Err(api_error(StatusCode::FORBIDDEN, "Agent ID mismatch"));
    }

    let issued = state
        .pki_service
        .issue_certificate(agent_id, &request.new_csr_pem, request.attestation.as_ref())
        .await
        .map_err(issuance_failed)?;

    Ok(Json(IssueCertificateResponse {
        certificate_pem: issued.certificate_pem,
        ca_cert_pem: state.pki_service.ca_cert_pem(),
        serial_number: issued.serial_number,
        expires_at: issued.expires_at.to_rfc3339(),
    }))
}

pub async fn revoke_certificate(
    State(state): State<AppState>,
    Path(agent_id): Path<Uuid>,
    Json(request): Json<RevokeCertificateRequest>,
) -> Result<StatusCode, ApiError> {
    state
        .pki_service
        .revoke_agent_certificate(agent_id, request.reason)
        .await
        .map_err(|e| {
            api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Failed to revoke certificate: {}", e),
            )
        })?;

    Ok(StatusCode::NO_CONTENT)
}

pub async fn get_crl(State(state): State<AppState>) -> Result<Json<CrlResponse>, ApiError> {
    let revoked_serials = state.pki_service.build_crl().await.map_err(|e| {
        api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Failed to build CRL: {}", e),
        )
    })?;

    Ok(Json(CrlResponse {
        revoked_serials,
        generated_at: Utc::now(),
    }))
}

#[derive(Deserialize)]
pub struct ProxyTicketRequest {
    pub agent_id: Uuid,
    pub workload_id: String,
}

#[derive(Serialize)]
pub struct ProxyTicketResponse {
    pub payload: String,
    pub signature: String,
    pub chain: String,
}

pub async fn issue_proxy_ticket(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<ProxyTicketRequest>,
) -> Result<Json<ProxyTicketResponse>, ApiError> {
    if !shared::internal_auth::is_authorized(&headers) {
        return Err(api_error(
            StatusCode::FORBIDDEN,
            "internal endpoint not accessible from this network",
        ));
    }

    let ticket = state
        .pki_service
        .sign_proxy_ticket(request.agent_id, &request.workload_id)
        .await
        .map_err(|e| {
            api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Failed to sign proxy ticket: {}", e),
            )
        })?;

    Ok(Json(ProxyTicketResponse {
        payload: ticket.payload,
        signature: ticket.signature,
        chain: ticket.chain,
    }))
}

pub async fn get_agent_endpoint(
    State(state): State<AppState>,
    Path(agent_id): Path<Uuid>,
) -> Result<Json<AgentEndpointResponse>, ApiError> {
    let agent = state
        .agent_registry
        .get_agent(agent_id)
        .await
        .ok_or_else(|| {
            api_error(
                StatusCode::NOT_FOUND,
                format!("Agent not found: {}", agent_id),
            )
        })?;

    let public_key_pem = crate::db::certificates::get_active_certificate(&state.db, agent_id)
        .await
        .ok()
        .flatten()
        .map(|c| c.public_key_pem);

    Ok(Json(AgentEndpointResponse {
        agent_id,
        hostname: agent.hostname,
        ip_address: agent.ip_address,
        public_key_pem,
    }))
}
