use axum::{extract::State, http::StatusCode, Json};
use shared::vault_principal::{PrincipalError, VaultPrincipal};

use crate::{
    handlers::{api_error, ApiError},
    server::AppState,
};

fn refusal(error: PrincipalError) -> ApiError {
    match error {
        PrincipalError::Invalid(reason) => api_error(StatusCode::BAD_REQUEST, reason),
        PrincipalError::Store(_) | PrincipalError::Helper(_) => {
            crate::log_warn!(
                "vault_principals",
                &format!("openbao refused error={error}")
            );
            api_error(
                StatusCode::BAD_GATEWAY,
                "secret store refused the principal",
            )
        }
    }
}

pub async fn apply_principal(
    State(state): State<AppState>,
    Json(principal): Json<VaultPrincipal>,
) -> Result<StatusCode, ApiError> {
    principal.apply(&state.openbao).await.map_err(refusal)?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn remove_principal(
    State(state): State<AppState>,
    Json(principal): Json<VaultPrincipal>,
) -> Result<StatusCode, ApiError> {
    principal.remove(&state.openbao).await.map_err(refusal)?;
    Ok(StatusCode::NO_CONTENT)
}
