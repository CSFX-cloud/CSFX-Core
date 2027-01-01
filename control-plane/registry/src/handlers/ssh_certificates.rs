use axum::{extract::State, http::StatusCode, Json};
use shared::ssh_certificate::{ApprovedRequest, SignedCertificate};

use crate::{
    handlers::{api_error, ApiError},
    server::AppState,
    services::ssh_certificates::{self, SigningError},
};

fn refusal(error: SigningError) -> ApiError {
    let status = match error {
        SigningError::Expired => StatusCode::GONE,
        SigningError::InvalidKey => StatusCode::BAD_REQUEST,
        SigningError::NotApproved => StatusCode::FORBIDDEN,
        SigningError::Store(_) => StatusCode::BAD_GATEWAY,
    };
    crate::log_warn!(
        "ssh_certificates",
        &format!("ssh certificate refused error={error}")
    );
    api_error(status, error.to_string())
}

pub async fn issue(
    State(state): State<AppState>,
    Json(request): Json<ApprovedRequest>,
) -> Result<Json<SignedCertificate>, ApiError> {
    ssh_certificates::issue(&state.openbao, &request)
        .await
        .map(Json)
        .map_err(refusal)
}
