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
use shared::{openbao::OpenBao, ssh_access, ssh_public_key};
use uuid::Uuid;

use crate::{auth::rbac::CanManageSystem, secret_rotation, AppState};

const SIGN_PATH: &str = "csfx-ssh/sign/admin";
const CERTIFICATE_TTL: &str = "15m";
const APPROVAL_WINDOW_MINUTES: i64 = 10;
const APPROVAL_VARIABLE: &str = "CSFX_SSH_APPROVAL_REQUIRED";
const HARDWARE_KEY_VARIABLE: &str = "CSFX_SSH_HARDWARE_KEY_REQUIRED";

type ApiError = (StatusCode, Json<Value>);
type Request = ssh_certificate_requests::Model;
type Column = ssh_certificate_requests::Column;

#[derive(Debug, Deserialize)]
pub struct CertificateRequest {
    pub agent_id: Uuid,
    pub public_key: String,
}

#[derive(Debug, Serialize)]
pub struct CertificateResponse {
    pub id: Uuid,
    pub agent_id: Uuid,
    pub requester_id: Uuid,
    pub status: &'static str,
    pub principal: String,
    pub public_key: String,
    pub certificate: Option<String>,
    pub approval_expires_at: NaiveDateTime,
}

fn error(status: StatusCode, message: &str) -> ApiError {
    (status, Json(json!({ "error": message })))
}

fn internal(err: impl std::fmt::Display) -> ApiError {
    tracing::error!(error = %err, "ssh certificate request failed");
    error(StatusCode::INTERNAL_SERVER_ERROR, "internal error")
}

fn required(variable: &str) -> bool {
    std::env::var(variable)
        .ok()
        .is_some_and(|value| secret_rotation::enabled(Some(&value)))
}

fn status(request: &Request, now: NaiveDateTime) -> &'static str {
    match (&request.certificate, request.expires_at > now) {
        (Some(_), _) => "issued",
        (None, true) => "pending",
        (None, false) => "expired",
    }
}

fn respond(request: Request, viewer: Uuid) -> CertificateResponse {
    let reveal = request.requester_id == viewer;
    CertificateResponse {
        id: request.id,
        agent_id: request.agent_id,
        requester_id: request.requester_id,
        status: status(&request, Utc::now().naive_utc()),
        principal: ssh_principal(request.agent_id),
        public_key: request.public_key,
        certificate: request.certificate.filter(|_| reveal),
        approval_expires_at: request.expires_at,
    }
}

fn accepted_key(raw: &str) -> Result<String, ApiError> {
    let key = ssh_public_key::normalize_user_key(raw)
        .ok_or_else(|| error(StatusCode::BAD_REQUEST, "unsupported ssh public key"))?;
    if required(HARDWARE_KEY_VARIABLE) && !ssh_public_key::is_hardware_backed(&key) {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "a hardware-backed ssh key is required",
        ));
    }
    Ok(key)
}

fn ensure_approvable(request: &Request, approver: Uuid) -> Result<(), ApiError> {
    if request.requester_id == approver {
        return Err(error(
            StatusCode::FORBIDDEN,
            "you cannot approve your own ssh certificate",
        ));
    }
    if request.approved_by.is_some() || request.certificate.is_some() {
        return Err(error(StatusCode::CONFLICT, "already approved"));
    }
    if status(request, Utc::now().naive_utc()) == "expired" {
        return Err(error(StatusCode::GONE, "certificate request expired"));
    }
    Ok(())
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

async fn ensure_node(state: &AppState, agent_id: Uuid) -> Result<(), ApiError> {
    Agents::find_by_id(agent_id)
        .one(&state.db_conn)
        .await
        .map_err(internal)?
        .map(|_| ())
        .ok_or_else(|| error(StatusCode::NOT_FOUND, "node not found"))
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

async fn insert(
    state: &AppState,
    requester_id: Uuid,
    agent_id: Uuid,
    public_key: String,
) -> Result<Request, ApiError> {
    let now = Utc::now().naive_utc();
    ssh_certificate_requests::ActiveModel {
        id: Set(Uuid::new_v4()),
        requester_id: Set(requester_id),
        agent_id: Set(agent_id),
        public_key: Set(public_key),
        approved_by: Set(None),
        certificate: Set(None),
        expires_at: Set(now + Duration::minutes(APPROVAL_WINDOW_MINUTES)),
        created_at: Set(now),
    }
    .insert(&state.db_conn)
    .await
    .map_err(internal)
}

async fn claim(state: &AppState, id: Uuid, approver: Uuid) -> Result<(), ApiError> {
    let claimed = SshCertificateRequests::update_many()
        .col_expr(Column::ApprovedBy, Expr::value(approver))
        .filter(Column::Id.eq(id))
        .filter(Column::ApprovedBy.is_null())
        .filter(Column::Certificate.is_null())
        .filter(Column::ExpiresAt.gt(Utc::now().naive_utc()))
        .exec(&state.db_conn)
        .await
        .map_err(internal)?;
    if claimed.rows_affected == 0 {
        return Err(error(StatusCode::CONFLICT, "already approved"));
    }
    Ok(())
}

async fn release(state: &AppState, id: Uuid) {
    let reset = SshCertificateRequests::update_many()
        .col_expr(Column::ApprovedBy, Expr::value(Option::<Uuid>::None))
        .filter(Column::Id.eq(id))
        .filter(Column::Certificate.is_null())
        .exec(&state.db_conn)
        .await;
    if let Err(err) = reset {
        tracing::error!(request_id = %id, error = %err, "failed to release ssh certificate approval");
    }
}

async fn store(state: &AppState, id: Uuid, certificate: String) -> Result<Request, ApiError> {
    SshCertificateRequests::update_many()
        .col_expr(Column::Certificate, Expr::value(certificate))
        .filter(Column::Id.eq(id))
        .exec(&state.db_conn)
        .await
        .map_err(internal)?;
    load(state, id).await
}

pub async fn request_certificate(
    CanManageSystem(claims): CanManageSystem,
    State(state): State<AppState>,
    Json(payload): Json<CertificateRequest>,
) -> Result<(StatusCode, Json<CertificateResponse>), ApiError> {
    let public_key = accepted_key(&payload.public_key)?;
    let openbao = ensure_open(&state).await?;
    ensure_node(&state, payload.agent_id).await?;
    let request = insert(&state, claims.user_id, payload.agent_id, public_key).await?;
    if required(APPROVAL_VARIABLE) {
        shared::audit!(
            claims.user_id,
            "ssh.certificate.requested",
            "agent",
            request.agent_id,
            request_id = request.id,
        );
        return Ok((StatusCode::ACCEPTED, Json(respond(request, claims.user_id))));
    }
    let certificate = sign(openbao, &request, None).await?;
    let request = store(&state, request.id, certificate).await?;
    Ok((StatusCode::CREATED, Json(respond(request, claims.user_id))))
}

pub async fn get_request(
    CanManageSystem(claims): CanManageSystem,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<CertificateResponse>, ApiError> {
    Ok(Json(respond(load(&state, id).await?, claims.user_id)))
}

pub async fn approve_request(
    CanManageSystem(claims): CanManageSystem,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<CertificateResponse>, ApiError> {
    let request = load(&state, id).await?;
    ensure_approvable(&request, claims.user_id)?;
    let openbao = ensure_open(&state).await?;
    claim(&state, id, claims.user_id).await?;
    let certificate = match sign(openbao, &request, Some(claims.user_id)).await {
        Ok(certificate) => certificate,
        Err(err) => {
            release(&state, id).await;
            return Err(err);
        }
    };
    let request = store(&state, id, certificate).await?;
    Ok(Json(respond(request, claims.user_id)))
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

    #[test]
    fn only_the_requester_sees_the_certificate() {
        let later = Utc::now().naive_utc() + Duration::minutes(1);
        let viewer = Uuid::new_v4();
        assert!(respond(request(Some("cert"), later), Uuid::nil())
            .certificate
            .is_some());
        assert!(respond(request(Some("cert"), later), viewer)
            .certificate
            .is_none());
    }

    #[test]
    fn approval_needs_another_admin_and_an_open_request() {
        let later = Utc::now().naive_utc() + Duration::minutes(1);
        let open = request(None, later);
        assert_eq!(
            ensure_approvable(&open, Uuid::nil()).unwrap_err().0,
            StatusCode::FORBIDDEN
        );
        assert!(ensure_approvable(&open, Uuid::new_v4()).is_ok());
        let claimed = Request {
            approved_by: Some(Uuid::new_v4()),
            ..request(None, later)
        };
        assert_eq!(
            ensure_approvable(&claimed, Uuid::new_v4()).unwrap_err().0,
            StatusCode::CONFLICT
        );
        let expired = request(None, Utc::now().naive_utc() - Duration::minutes(1));
        assert_eq!(
            ensure_approvable(&expired, Uuid::new_v4()).unwrap_err().0,
            StatusCode::GONE
        );
    }
}
