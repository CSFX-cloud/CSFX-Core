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
use super::functions::{authorize_secrets, bad_request, load, FunctionResponse};
use super::image_resolution;
use super::workloads::ensure_image_allowed;
use crate::{
    auth::rbac::{CanManageResourceGroups, CanViewResourceGroups},
    functions::source::{self, Source, SourceChanges, SourceError},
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
    source: Option<SourceChanges>,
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

enum Upload {
    Code(Vec<u8>),
    Image(String),
}

impl Upload {
    fn parse(request: DeployRequest) -> Result<Self, &'static str> {
        match (request.code_base64, request.image) {
            (Some(code), None) => STANDARD
                .decode(code)
                .map(Self::Code)
                .map_err(|_| "code_base64 is not valid base64"),
            (None, Some(image)) => Ok(Self::Image(image)),
            _ => Err("set either code_base64, source or image"),
        }
    }
}

fn artifact(runtime: FunctionRuntime, upload: Upload) -> Result<Artifact, &'static str> {
    match (runtime, upload) {
        (FunctionRuntime::Nodejs, Upload::Code(code)) => zip_artifact(NODEJS_IMAGE, code),
        (FunctionRuntime::Python, Upload::Code(code)) => zip_artifact(PYTHON_IMAGE, code),
        (FunctionRuntime::Image, Upload::Image(image)) => custom_image(&image),
        (FunctionRuntime::Image, Upload::Code(_)) => Err("image functions do not accept code"),
        _ => Err("only image functions accept an image"),
    }
}

fn zip_artifact(image: &str, code: Vec<u8>) -> Result<Artifact, &'static str> {
    if code.len() > MAX_CODE_BYTES {
        return Err("the function code exceeds 10 MiB");
    }
    if !code.starts_with(ZIP_MAGIC) {
        return Err("the function code must be a zip file");
    }
    Ok(Artifact {
        image: image.to_string(),
        code: Some(code),
    })
}

fn custom_image(image: &str) -> Result<Artifact, &'static str> {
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

fn source_error(failure: SourceError) -> ApiError {
    match failure {
        SourceError::Write(_) => internal(failure),
        _ => bad_request(&failure.to_string()),
    }
}

async fn on_worker<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, SourceError> + Send + 'static,
) -> Result<T, ApiError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(internal)?
        .map_err(source_error)
}

async fn stored_code(
    state: &AppState,
    function_id: Uuid,
    version_id: Uuid,
) -> Result<Vec<u8>, ApiError> {
    function_versions::Entity::find_by_id(version_id)
        .filter(function_versions::Column::FunctionId.eq(function_id))
        .one(&state.db_conn)
        .await
        .map_err(internal)?
        .and_then(|version| version.code)
        .ok_or_else(|| error(StatusCode::NOT_FOUND, "the version has no code"))
}

async fn show_source(
    CanManageResourceGroups(_claims): CanManageResourceGroups,
    State(state): State<AppState>,
    Path((group_id, function_id, version_id)): Path<(Uuid, Uuid, Uuid)>,
) -> Result<Json<Source>, ApiError> {
    load(&state, group_id, function_id).await?;
    let code = stored_code(&state, function_id, version_id).await?;
    on_worker(move || source::read(&code)).await.map(Json)
}

async fn apply_changes(
    state: &AppState,
    function: &functions::Model,
    changes: SourceChanges,
) -> Result<Vec<u8>, ApiError> {
    if changes.base_version_id != function.current_version_id {
        return Err(error(
            StatusCode::CONFLICT,
            "another version became active in the meantime",
        ));
    }
    let base = match changes.base_version_id {
        Some(version_id) => Some(stored_code(state, function.id, version_id).await?),
        None => None,
    };
    on_worker(move || source::build(base.as_deref(), &changes)).await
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
    let upload = match request.source {
        Some(changes) => Upload::Code(apply_changes(&state, &function, changes).await?),
        None => Upload::parse(request).map_err(bad_request)?,
    };
    let mut artifact = artifact(runtime, upload).map_err(bad_request)?;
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
        .route(
            &format!("{function}/versions/{{version_id}}/source"),
            get(show_source),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn upload(code: Option<&[u8]>, image: Option<&str>) -> Result<Upload, &'static str> {
        Upload::parse(DeployRequest {
            code_base64: code.map(|code| STANDARD.encode(code)),
            image: image.map(str::to_string),
            source: None,
        })
    }

    #[test]
    fn code_must_be_a_small_zip() {
        let deploy = |code: &[u8]| artifact(FunctionRuntime::Nodejs, Upload::Code(code.to_vec()));
        assert_eq!(deploy(b"PK\x03\x04rest").unwrap().image, NODEJS_IMAGE);
        assert!(deploy(b"plain").is_err());
        let mut large = ZIP_MAGIC.to_vec();
        large.resize(MAX_CODE_BYTES + 1, 0);
        assert!(deploy(&large).is_err());
    }

    #[test]
    fn uploads_hold_either_code_or_an_image() {
        assert!(upload(None, None).is_err());
        assert!(upload(Some(ZIP_MAGIC), Some("x")).is_err());
        let image = upload(None, Some("x")).unwrap();
        assert!(artifact(FunctionRuntime::Python, image).is_err());
        let code = upload(Some(ZIP_MAGIC), None).unwrap();
        assert!(artifact(FunctionRuntime::Image, code).is_err());
    }

    #[test]
    fn image_functions_take_only_registry_images() {
        let deploy = |image: &str| artifact(FunctionRuntime::Image, Upload::Image(image.into()));
        assert!(deploy("ghcr.io/a/b:1").is_ok());
        for bad in ["", "bucket://x/y", "https://x/y"] {
            assert!(deploy(bad).is_err(), "{bad}");
        }
    }
}
