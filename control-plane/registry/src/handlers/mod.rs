use axum::{http::StatusCode, Json};

use crate::models::agent::ErrorResponse;

pub mod admin;
pub mod agent;
pub mod master_join;
pub mod pki;
pub mod ssh_certificates;
pub mod vault_principals;

pub type ApiError = (StatusCode, Json<ErrorResponse>);

pub fn api_error(status: StatusCode, message: impl Into<String>) -> ApiError {
    (
        status,
        Json(ErrorResponse {
            error: message.into(),
        }),
    )
}
