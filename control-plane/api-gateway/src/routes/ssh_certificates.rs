use axum::{
    extract::{Path, State},
    http::{Method, StatusCode},
    response::Json,
    routing::{get, post},
    Router,
};
use chrono::{Duration, NaiveDateTime, Utc};
use csfx_agent_api::ssh_principal;
use entity::{ssh_certificate_requests, Agents, SshCertificateRequests};
use sea_orm::{
    sea_query::Expr, ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, QueryFilter,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use shared::{
    openbao::OpenBao,
    ssh_access,
    ssh_public_key::{self, USER_KEY_TYPES},
};
use uuid::Uuid;

use crate::{auth::rbac::CanManageSystem, AppState};

const SIGN_PATH: &str = "csfx-ssh/sign/admin";
const CERTIFICATE_TTL: &str = "15m";
const APPROVAL_WINDOW_MINUTES: i64 = 10;
const APPROVAL_VARIABLE: &str = "CSFX_SSH_APPROVAL_REQUIRED";
const HARDWARE_KEY_VARIABLE: &str = "CSFX_SSH_HARDWARE_KEY_REQUIRED";

type ApiError = (StatusCode, Json<Value>);
type Request = ssh_certificate_requests::Model;

#[derive(Debug, Deserialize)]
pub struct CertificateRequest {
    pub agent_id: Uuid,
    pub public_key: String,
}

#[derive(Debug, Serialize)]
pub struct CertificateResponse {
    pub id: Uuid,
    pub agent_id: Uuid,
    pub status: &'static str,
    pub principal: String,
    pub certificate: Option<String>,
    pub expires_at: NaiveDateTime,
}

fn error(status: StatusCode, message: &str) -> ApiError {
    (status, Json(json!({ "error": message })))
}

fn internal(err: impl std::fmt::Display) -> ApiError {
    tracing::error!(error = %err, "ssh certificate request failed");
    error(StatusCode::INTERNAL_SERVER_ERROR, "internal error")
}

fn enabled(variable: &str) -> bool {
    std::env::var(variable).is_ok_and(|value| matches!(value.as_str(), "1" | "true"))
}

fn status(request: &Request, now: NaiveDateTime) -> &'static str {
    match (&request.certificate, request.expires_at > now) {
        (Some(_), _) => "issued",
        (None, true) => "pending",
        (None, false) => "expired",
    }
}

fn respond(request: Request, reveal: bool) -> CertificateResponse {
    CertificateResponse {
        id: request.id,
        agent_id: request.agent_id,
        status: status(&request, Utc::now().naive_utc()),
        principal: ssh_principal(request.agent_id),
        certificate: request.certificate.filter(|_| reveal),
        expires_at: request.expires_at,
    }
}

fn accepted_key(raw: &str) -> Result<String, ApiError> {
    let key = ssh_public_key::normalize(raw, USER_KEY_TYPES)
        .ok_or_else(|| error(StatusCode::BAD_REQUEST, "unsupported ssh public key"))?;
    if enabled(HARDWARE_KEY_VARIABLE) && !ssh_public_key::is_hardware_backed(&key) {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "a hardware-backed ssh key is required",
        ));
    }
    Ok(key)
}

async fn ensure_open(state: &AppState) -> Result<&OpenBao, ApiError> {
    let access = ssh_access::load(&state.db_conn).await.map_err(internal)?;
    if !access.is_open() {
        return Err(error(StatusCode::CONFLICT, "ssh access is disabled"));
    }
    state
        .openbao
        .as_ref()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "openbao is unavailable"))
}

async fn sign(
    openbao: &OpenBao,
    request: &Request,
    approved_by: Option<Uuid>,
) -> Result<String, ApiError> {
    let body = json!({
        "public_key": request.public_key,
        "valid_principals": ssh_principal(request.agent_id),
        "cert_type": "user",
        "key_id": format!("{}:{}", request.requester_id, request.id),
        "ttl": CERTIFICATE_TTL,
    });
    let response = openbao
        .request(Method::POST, SIGN_PATH, Some(&body))
        .await
        .map_err(internal)?
        .ok_or_else(|| internal("openbao returned no certificate"))?;
    let data = &response["data"];
    let certificate = data["signed_key"]
        .as_str()
        .ok_or_else(|| internal("openbao returned no signed key"))?;
    shared::audit!(
        approved_by.unwrap_or(request.requester_id),
        "ssh.certificate.issued",
        "agent",
        request.agent_id,
        request_id = request.id,
        requester_id = request.requester_id,
        serial = data["serial_number"].as_str().unwrap_or_default(),
        ttl = CERTIFICATE_TTL,
    );
    Ok(certificate.trim().to_string())
}

async fn load(state: &AppState, id: Uuid) -> Result<Request, ApiError> {
    SshCertificateRequests::find_by_id(id)
        .one(&state.db_conn)
        .await
        .map_err(internal)?
        .ok_or_else(|| error(StatusCode::NOT_FOUND, "certificate request not found"))
}

pub async fn request_certificate(
    CanManageSystem(claims): CanManageSystem,
    State(state): State<AppState>,
    Json(payload): Json<CertificateRequest>,
) -> Result<(StatusCode, Json<CertificateResponse>), ApiError> {
    let public_key = accepted_key(&payload.public_key)?;
    let openbao = ensure_open(&state).await?;
    Agents::find_by_id(payload.agent_id)
        .one(&state.db_conn)
        .await
        .map_err(internal)?
        .ok_or_else(|| error(StatusCode::NOT_FOUND, "node not found"))?;
    let now = Utc::now().naive_utc();
    let mut request = ssh_certificate_requests::ActiveModel {
        id: Set(Uuid::new_v4()),
        requester_id: Set(claims.user_id),
        agent_id: Set(payload.agent_id),
        public_key: Set(public_key),
        approved_by: Set(None),
        certificate: Set(None),
        expires_at: Set(now + Duration::minutes(APPROVAL_WINDOW_MINUTES)),
        created_at: Set(now),
    }
    .insert(&state.db_conn)
    .await
    .map_err(internal)?;
    if enabled(APPROVAL_VARIABLE) {
        shared::audit!(
            claims.user_id,
            "ssh.certificate.requested",
            "agent",
            request.agent_id,
            request_id = request.id,
        );
        return Ok((StatusCode::ACCEPTED, Json(respond(request, true))));
    }
    let certificate = sign(openbao, &request, None).await?;
    let mut active: ssh_certificate_requests::ActiveModel = request.into();
    active.certificate = Set(Some(certificate));
    request = active.update(&state.db_conn).await.map_err(internal)?;
    Ok((StatusCode::CREATED, Json(respond(request, true))))
}

pub async fn get_request(
    CanManageSystem(claims): CanManageSystem,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<CertificateResponse>, ApiError> {
    let request = load(&state, id).await?;
    if request.requester_id != claims.user_id {
        return Err(error(
            StatusCode::NOT_FOUND,
            "certificate request not found",
        ));
    }
    Ok(Json(respond(request, true)))
}

pub async fn approve_request(
    CanManageSystem(claims): CanManageSystem,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<CertificateResponse>, ApiError> {
    let request = load(&state, id).await?;
    if request.requester_id == claims.user_id {
        return Err(error(
            StatusCode::FORBIDDEN,
            "you cannot approve your own ssh certificate",
        ));
    }
    match status(&request, Utc::now().naive_utc()) {
        "issued" => return Err(error(StatusCode::CONFLICT, "already approved")),
        "expired" => return Err(error(StatusCode::GONE, "certificate request expired")),
        _ => {}
    }
    let openbao = ensure_open(&state).await?;
    let certificate = sign(openbao, &request, Some(claims.user_id)).await?;
    let claimed = SshCertificateRequests::update_many()
        .col_expr(
            ssh_certificate_requests::Column::Certificate,
            Expr::value(certificate),
        )
        .col_expr(
            ssh_certificate_requests::Column::ApprovedBy,
            Expr::value(claims.user_id),
        )
        .filter(ssh_certificate_requests::Column::Id.eq(id))
        .filter(ssh_certificate_requests::Column::Certificate.is_null())
        .exec(&state.db_conn)
        .await
        .map_err(internal)?;
    if claimed.rows_affected == 0 {
        return Err(error(StatusCode::CONFLICT, "already approved"));
    }
    Ok(Json(respond(load(&state, id).await?, false)))
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/ssh/certificates", post(request_certificate))
        .route("/ssh/certificates/{id}", get(get_request))
        .route("/ssh/certificates/{id}/approve", post(approve_request))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(certificate: Option<&str>, expires_at: NaiveDateTime) -> Request {
        Request {
            id: Uuid::nil(),
            requester_id: Uuid::nil(),
            agent_id: Uuid::nil(),
            public_key: String::new(),
            approved_by: None,
            certificate: certificate.map(str::to_string),
            expires_at,
            created_at: expires_at,
        }
    }

    #[test]
    fn status_follows_certificate_and_window() {
        let now = Utc::now().naive_utc();
        let later = now + Duration::minutes(1);
        assert_eq!(status(&request(None, later), now), "pending");
        assert_eq!(status(&request(None, now), later), "expired");
        assert_eq!(status(&request(Some("cert"), now), later), "issued");
    }
}
