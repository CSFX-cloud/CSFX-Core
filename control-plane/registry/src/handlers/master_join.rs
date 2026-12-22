use axum::{extract::State, http::HeaderMap, http::StatusCode, Json};
use reqwest::Method;
use serde::Serialize;

use crate::{
    handlers::{api_error, ApiError},
    server::AppState,
};

const SECRET_PATH: &str = "auth/approle/role/csfx-master-join/secret-id";
const ISSUING_SERVICE: &str = "api-gateway";

#[derive(Serialize)]
pub struct MasterJoinSecret {
    secret_id: String,
}

fn authorize(caller: Option<String>) -> Result<(), ApiError> {
    if caller.as_deref() == Some(ISSUING_SERVICE) {
        return Ok(());
    }
    Err(api_error(
        StatusCode::FORBIDDEN,
        "only the api gateway may request a master join secret",
    ))
}

fn refused(detail: &str) -> ApiError {
    crate::log_warn!(
        "master_join",
        &format!("openbao issued no join secret error={detail}")
    );
    api_error(
        StatusCode::BAD_GATEWAY,
        "secret store issued no master join secret",
    )
}

pub async fn issue_secret(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<MasterJoinSecret>, ApiError> {
    authorize(shared::internal_auth::authorized_caller(&headers))?;
    let response = state
        .openbao
        .request(Method::POST, SECRET_PATH, None)
        .await
        .map_err(|e| refused(&e.to_string()))?;
    let secret_id = response
        .as_ref()
        .and_then(|body| body["data"]["secret_id"].as_str())
        .ok_or_else(|| refused("response carried no secret id"))?
        .to_string();
    crate::log_info!("master_join", "issued single use master join secret");
    Ok(Json(MasterJoinSecret { secret_id }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_api_gateway_is_authorized() {
        assert!(authorize(Some(ISSUING_SERVICE.to_string())).is_ok());
        for caller in [None, Some("scheduler".to_string())] {
            let (status, _) = authorize(caller).unwrap_err();
            assert_eq!(status, StatusCode::FORBIDDEN);
        }
    }
}
