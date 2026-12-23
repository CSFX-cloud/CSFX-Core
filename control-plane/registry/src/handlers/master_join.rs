use axum::{extract::State, http::StatusCode, Json};
use reqwest::Method;
use serde::Serialize;

use crate::{
    handlers::{api_error, ApiError},
    server::AppState,
};

const SECRET_PATH: &str = "auth/approle/role/csfx-master-join/secret-id";

#[derive(Serialize)]
pub struct MasterJoinSecret {
    secret_id: String,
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
) -> Result<Json<MasterJoinSecret>, ApiError> {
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
