use axum::{
    extract::{Path, State},
    http::{Method, StatusCode},
    response::Json,
    routing::{get, post},
    Router,
};
use chrono::{DateTime, NaiveDateTime, Utc};
use csfx_agent_api::ssh_principal;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use shared::{openbao::OpenBao, ssh_access, ssh_public_key};
use uuid::Uuid;

use crate::{
    auth::rbac::CanManageSystem,
    secret_rotation,
    ssh_certificate_store::{self as store, Request},
    AppState,
};

const SIGN_PATH: &str = "csfx-ssh/sign/admin";
const CERTIFICATE_TTL: &str = "15m";
const APPROVAL_VARIABLE: &str = "CSFX_SSH_APPROVAL_REQUIRED";
const HARDWARE_KEY_VARIABLE: &str = "CSFX_SSH_HARDWARE_KEY_REQUIRED";

type ApiError = (StatusCode, Json<Value>);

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
    pub approval_expires_at: DateTime<Utc>,
}

#[derive(Debug, Serialize)]
pub struct PendingRequest {
    pub id: Uuid,
    pub agent_id: Uuid,
    pub node: Option<String>,
    pub requester_id: Uuid,
    pub requester: Option<String>,
    pub principal: String,
    pub public_key: String,
    pub approval_expires_at: DateTime<Utc>,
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
        approval_expires_at: request.expires_at.and_utc(),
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
    let known = store::node_names(&state.db_conn, vec![agent_id])
        .await
        .map_err(internal)?;
    if !known.contains_key(&agent_id) {
        return Err(error(StatusCode::NOT_FOUND, "node not found"));
    }
    Ok(())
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
    store::load(&state.db_conn, id)
        .await
        .map_err(internal)?
        .ok_or_else(|| error(StatusCode::NOT_FOUND, "certificate request not found"))
}

async fn save_certificate(
    state: &AppState,
    id: Uuid,
    certificate: String,
) -> Result<Request, ApiError> {
    store::store(&state.db_conn, id, certificate)
        .await
        .map_err(internal)?;
    load(state, id).await
}

async fn sign_claimed(
    state: &AppState,
    openbao: &OpenBao,
    request: &Request,
    approver: Uuid,
) -> Result<String, ApiError> {
    if !store::claim(&state.db_conn, request.id, approver)
        .await
        .map_err(internal)?
    {
        return Err(error(StatusCode::CONFLICT, "already approved"));
    }
    let signed = sign(openbao, request, Some(approver)).await;
    if signed.is_err() {
        if let Err(err) = store::release(&state.db_conn, request.id).await {
            tracing::error!(request_id = %request.id, error = %err, "failed to release ssh certificate approval");
        }
    }
    signed
}

pub async fn list_pending(
    CanManageSystem(_claims): CanManageSystem,
    State(state): State<AppState>,
) -> Result<Json<Vec<PendingRequest>>, ApiError> {
    let db = &state.db_conn;
    let requests = store::pending(db).await.map_err(internal)?;
    let requester_ids = requests
        .iter()
        .map(|request| request.requester_id)
        .collect();
    let users = store::user_names(db, requester_ids)
        .await
        .map_err(internal)?;
    let agent_ids = requests.iter().map(|request| request.agent_id).collect();
    let nodes = store::node_names(db, agent_ids).await.map_err(internal)?;
    let listed = requests
        .into_iter()
        .map(|request| PendingRequest {
            id: request.id,
            agent_id: request.agent_id,
            node: nodes.get(&request.agent_id).cloned(),
            requester_id: request.requester_id,
            requester: users.get(&request.requester_id).cloned(),
            principal: ssh_principal(request.agent_id),
            public_key: request.public_key,
            approval_expires_at: request.expires_at.and_utc(),
        })
        .collect();
    Ok(Json(listed))
}

pub async fn request_certificate(
    CanManageSystem(claims): CanManageSystem,
    State(state): State<AppState>,
    Json(payload): Json<CertificateRequest>,
) -> Result<(StatusCode, Json<CertificateResponse>), ApiError> {
    let public_key = accepted_key(&payload.public_key)?;
    let openbao = ensure_open(&state).await?;
    ensure_node(&state, payload.agent_id).await?;
    let request = store::insert(&state.db_conn, claims.user_id, payload.agent_id, public_key)
        .await
        .map_err(internal)?;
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
    let request = save_certificate(&state, request.id, certificate).await?;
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
    let certificate = sign_claimed(&state, openbao, &request, claims.user_id).await?;
    let request = save_certificate(&state, id, certificate).await?;
    Ok(Json(respond(request, claims.user_id)))
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/ssh/certificates",
            get(list_pending).post(request_certificate),
        )
        .route("/ssh/certificates/{id}", get(get_request))
        .route("/ssh/certificates/{id}/approve", post(approve_request))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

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
