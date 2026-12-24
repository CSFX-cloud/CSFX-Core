use axum::{
    extract::{DefaultBodyLimit, Path, State},
    http::StatusCode,
    response::Json,
    routing::{get, post},
    Router,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use chrono::{NaiveDateTime, Utc};
use csfx_agent_api::functions::{FunctionRuntime, MAX_CODE_BYTES};
use entity::entities::{function_versions, functions};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbErr, EntityTrait, FromQueryResult,
    QueryFilter, QueryOrder, QuerySelect, Set, TransactionTrait,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use uuid::Uuid;

use super::cluster::{error, internal, ApiError};
use super::functions::{authorize_secrets, load, FunctionResponse};
use super::image_resolution;
use super::workloads::ensure_image_allowed;
use crate::{
    auth::rbac::{CanManageResourceGroups, CanViewResourceGroups},
    AppState,
};

const NODEJS_IMAGE: &str = "docker.io/library/node:24-slim";
const PYTHON_IMAGE: &str = "docker.io/library/python:3.13-slim";
const ZIP_MAGIC: &[u8] = b"PK\x03\x04";
const KEPT_VERSIONS: i32 = 10;
const MAX_REQUEST_BYTES: usize = MAX_CODE_BYTES * 3 / 2;
const MAX_IMAGE_LENGTH: usize = 512;

#[derive(Debug, Deserialize)]
struct DeployRequest {
    code_base64: Option<String>,
    image: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
struct Artifact {
    image: String,
    code: Option<Vec<u8>>,
}

#[derive(Debug, FromQueryResult)]
struct VersionRow {
    id: Uuid,
    number: i32,
    image: String,
    size_bytes: i64,
    created_at: NaiveDateTime,
}

#[derive(Debug, Serialize)]
struct VersionResponse {
    id: Uuid,
    number: i32,
    image: String,
    size_bytes: i64,
    created_at: String,
    active: bool,
}

fn artifact(runtime: FunctionRuntime, request: DeployRequest) -> Result<Artifact, &'static str> {
    let standard_image = match runtime {
        FunctionRuntime::Nodejs => NODEJS_IMAGE,
        FunctionRuntime::Python => PYTHON_IMAGE,
        FunctionRuntime::Image => return custom_image(request),
    };
    if request.image.is_some() {
        return Err("only image functions accept an image");
    }
    let code = request.code_base64.ok_or("code_base64 is required")?;
    let code = STANDARD
        .decode(code)
        .map_err(|_| "code_base64 is not valid base64")?;
    if code.len() > MAX_CODE_BYTES {
        return Err("the function code exceeds 10 MiB");
    }
    if !code.starts_with(ZIP_MAGIC) {
        return Err("the function code must be a zip file");
    }
    Ok(Artifact {
        image: standard_image.to_string(),
        code: Some(code),
    })
}

fn custom_image(request: DeployRequest) -> Result<Artifact, &'static str> {
    if request.code_base64.is_some() {
        return Err("image functions do not accept code");
    }
    let image = request.image.ok_or("image is required")?;
    let image = image.trim();
    if image.is_empty() || image.len() > MAX_IMAGE_LENGTH || image.contains("://") {
        return Err("image is not a valid container image");
    }
    Ok(Artifact {
        image: image.to_string(),
        code: None,
    })
}

async fn list_versions(
    CanViewResourceGroups(_claims): CanViewResourceGroups,
    State(state): State<AppState>,
    Path((group_id, function_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<Vec<VersionResponse>>, ApiError> {
    let function = load(&state, group_id, function_id).await?;
    let rows = function_versions::Entity::find()
        .select_only()
        .columns([
            function_versions::Column::Id,
            function_versions::Column::Number,
            function_versions::Column::Image,
            function_versions::Column::SizeBytes,
            function_versions::Column::CreatedAt,
        ])
        .filter(function_versions::Column::FunctionId.eq(function_id))
        .order_by_desc(function_versions::Column::Number)
        .into_model::<VersionRow>()
        .all(&state.db_conn)
        .await
        .map_err(internal)?;
    Ok(Json(
        rows.into_iter()
            .map(|row| VersionResponse {
                active: function.current_version_id == Some(row.id),
                id: row.id,
                number: row.number,
                image: row.image,
                size_bytes: row.size_bytes,
                created_at: row.created_at.and_utc().to_rfc3339(),
            })
            .collect(),
    ))
}

async fn next_number(db: &impl ConnectionTrait, function_id: Uuid) -> Result<i32, DbErr> {
    functions::Entity::find_by_id(function_id)
        .lock_exclusive()
        .one(db)
        .await?
        .ok_or_else(|| DbErr::RecordNotFound(function_id.to_string()))?;
    let latest: Option<i32> = function_versions::Entity::find()
        .select_only()
        .column(function_versions::Column::Number)
        .filter(function_versions::Column::FunctionId.eq(function_id))
        .order_by_desc(function_versions::Column::Number)
        .into_tuple()
        .one(db)
        .await?;
    Ok(latest.unwrap_or(0) + 1)
}

async fn activate(
    db: &impl ConnectionTrait,
    function_id: Uuid,
    version_id: Uuid,
) -> Result<functions::Model, DbErr> {
    functions::ActiveModel {
        id: Set(function_id),
        current_version_id: Set(Some(version_id)),
        revision_id: Set(Uuid::new_v4()),
        updated_at: Set(Utc::now().naive_utc()),
        ..Default::default()
    }
    .update(db)
    .await
}

async fn store_version(
    state: &AppState,
    function_id: Uuid,
    artifact: Artifact,
) -> Result<functions::Model, DbErr> {
    let transaction = state.db_conn.begin().await?;
    let number = next_number(&transaction, function_id).await?;
    let version_id = Uuid::new_v4();
    function_versions::ActiveModel {
        id: Set(version_id),
        function_id: Set(function_id),
        number: Set(number),
        image: Set(artifact.image),
        size_bytes: Set(artifact.code.as_ref().map_or(0, Vec::len) as i64),
        code: Set(artifact.code),
        created_at: Set(Utc::now().naive_utc()),
    }
    .insert(&transaction)
    .await?;
    function_versions::Entity::delete_many()
        .filter(function_versions::Column::FunctionId.eq(function_id))
        .filter(function_versions::Column::Number.lte(number - KEPT_VERSIONS))
        .exec(&transaction)
        .await?;
    let function = activate(&transaction, function_id, version_id).await?;
    transaction.commit().await?;
    Ok(function)
}

async fn deploy_version(
    CanManageResourceGroups(claims): CanManageResourceGroups,
    State(state): State<AppState>,
    Path((group_id, function_id)): Path<(Uuid, Uuid)>,
    Json(request): Json<DeployRequest>,
) -> Result<(StatusCode, Json<FunctionResponse>), ApiError> {
    let function = load(&state, group_id, function_id).await?;
    let runtime = FunctionRuntime::parse(&function.runtime)
        .ok_or_else(|| internal("stored function runtime is unknown"))?;
    let mut artifact =
        artifact(runtime, request).map_err(|message| error(StatusCode::BAD_REQUEST, message))?;
    if runtime == FunctionRuntime::Image {
        ensure_image_allowed(&artifact.image, group_id)?;
        artifact.image = image_resolution::resolve(&state, group_id, &artifact.image).await;
    }
    authorize_secrets(&state, &claims, group_id, &HashMap::new(), Some(&function)).await?;
    let function = store_version(&state, function_id, artifact)
        .await
        .map_err(internal)?;
    tracing::info!(user_id = %claims.user_id, function_id = %function_id, version_id = ?function.current_version_id, "function version deployed");
    Ok((StatusCode::CREATED, Json(function.into())))
}

async fn promote_version(
    CanManageResourceGroups(claims): CanManageResourceGroups,
    State(state): State<AppState>,
    Path((group_id, function_id, version_id)): Path<(Uuid, Uuid, Uuid)>,
) -> Result<Json<FunctionResponse>, ApiError> {
    let function = load(&state, group_id, function_id).await?;
    let known: Option<Uuid> = function_versions::Entity::find_by_id(version_id)
        .select_only()
        .column(function_versions::Column::Id)
        .filter(function_versions::Column::FunctionId.eq(function_id))
        .into_tuple()
        .one(&state.db_conn)
        .await
        .map_err(internal)?;
    if known.is_none() {
        return Err(error(StatusCode::NOT_FOUND, "version not found"));
    }
    authorize_secrets(&state, &claims, group_id, &HashMap::new(), Some(&function)).await?;
    let function = activate(&state.db_conn, function_id, version_id)
        .await
        .map_err(internal)?;
    tracing::info!(user_id = %claims.user_id, function_id = %function_id, version_id = %version_id, "function version promoted");
    Ok(Json(function.into()))
}

pub(super) fn routes(function: &str) -> Router<AppState> {
    Router::new()
        .route(
            &format!("{function}/versions"),
            get(list_versions)
                .post(deploy_version)
                .layer(DefaultBodyLimit::max(MAX_REQUEST_BYTES)),
        )
        .route(
            &format!("{function}/versions/{{version_id}}/promote"),
            post(promote_version),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(code: Option<&[u8]>, image: Option<&str>) -> DeployRequest {
        DeployRequest {
            code_base64: code.map(|code| STANDARD.encode(code)),
            image: image.map(str::to_string),
        }
    }

    #[test]
    fn code_must_be_a_small_zip() {
        let node = FunctionRuntime::Nodejs;
        let stored = artifact(node, request(Some(b"PK\x03\x04rest"), None)).unwrap();
        assert_eq!(stored.image, NODEJS_IMAGE);
        assert!(artifact(node, request(Some(b"plain"), None)).is_err());
        assert!(artifact(node, request(None, None)).is_err());
        assert!(artifact(node, request(Some(ZIP_MAGIC), Some("x"))).is_err());
        let mut large = ZIP_MAGIC.to_vec();
        large.resize(MAX_CODE_BYTES + 1, 0);
        assert!(artifact(node, request(Some(&large), None)).is_err());
    }

    #[test]
    fn image_functions_take_only_registry_images() {
        let image = FunctionRuntime::Image;
        assert!(artifact(image, request(None, Some("ghcr.io/a/b:1"))).is_ok());
        for bad in ["", "bucket://x/y", "https://x/y"] {
            assert!(artifact(image, request(None, Some(bad))).is_err(), "{bad}");
        }
        assert!(artifact(image, request(Some(ZIP_MAGIC), Some("x"))).is_err());
    }
}
