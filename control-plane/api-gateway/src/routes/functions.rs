use std::collections::HashMap;
use std::time::Instant;

use axum::{
    extract::{DefaultBodyLimit, Path, State},
    http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode},
    response::Json,
    routing::{get, post},
    Router,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use chrono::Utc;
use csfx_agent_api::functions::{FunctionRuntime, COLD_START_HEADER, MAX_PAYLOAD_BYTES};
use entity::entities::functions;
use sea_orm::{ActiveModelTrait, ColumnTrait, EntityTrait, QueryFilter, QueryOrder, Set, SqlErr};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use shared::{env_secrets, validate};
use uuid::Uuid;

use super::cluster::{error, internal, ApiError};
use super::function_versions;
use super::ingress::ensure_group;
use super::workloads::secret_ref_error;
use crate::{
    auth::jwt::Claims,
    auth::rbac::{CanManageResourceGroups, CanViewResourceGroups},
    functions::dispatch::{self, forwardable, log_of, Call, DispatchError},
    workload_secrets, AppState,
};

const MEMORY_MIB: std::ops::RangeInclusive<i32> = 128..=8192;
const TIMEOUT_SECONDS: std::ops::RangeInclusive<i32> = 1..=900;
const MAX_INSTANCES: i32 = 100;
const MAX_ENV_BYTES: usize = 32 * 1024;
const MAX_HANDLER_LENGTH: usize = 255;
const RESERVED_ENV_PREFIX: &str = "CSFX_";
const PORT_VARIABLE: &str = "PORT";

#[derive(Debug, Deserialize)]
pub struct FunctionSettings {
    pub handler: Option<String>,
    #[serde(default = "default_memory")]
    pub memory_mib: i32,
    #[serde(default = "default_timeout")]
    pub timeout_seconds: i32,
    #[serde(default)]
    pub min_instances: i32,
    #[serde(default = "default_max_instances")]
    pub max_instances: i32,
    #[serde(default)]
    pub env_vars: HashMap<String, String>,
}

fn default_memory() -> i32 {
    256
}

fn default_timeout() -> i32 {
    30
}

fn default_max_instances() -> i32 {
    10
}

#[derive(Debug, Deserialize)]
pub struct CreateFunctionRequest {
    pub name: String,
    pub runtime: FunctionRuntime,
    #[serde(flatten)]
    pub settings: FunctionSettings,
}

#[derive(Debug, Serialize)]
pub struct FunctionResponse {
    pub id: Uuid,
    pub resource_group_id: Uuid,
    pub name: String,
    pub runtime: String,
    pub handler: Option<String>,
    pub memory_mib: i32,
    pub timeout_seconds: i32,
    pub min_instances: i32,
    pub max_instances: i32,
    pub env_vars: Option<Value>,
    pub current_version_id: Option<Uuid>,
    pub created_at: String,
    pub updated_at: String,
}

impl From<functions::Model> for FunctionResponse {
    fn from(function: functions::Model) -> Self {
        Self {
            env_vars: env_secrets::redact(
                &function.env_vars,
                &env_secrets::function_env(function.id),
            ),
            id: function.id,
            resource_group_id: function.resource_group_id,
            name: function.name,
            runtime: function.runtime,
            handler: function.handler,
            memory_mib: function.memory_mib,
            timeout_seconds: function.timeout_seconds,
            min_instances: function.min_instances,
            max_instances: function.max_instances,
            current_version_id: function.current_version_id,
            created_at: function.created_at.and_utc().to_rfc3339(),
            updated_at: function.updated_at.and_utc().to_rfc3339(),
        }
    }
}

fn bad_request(message: &str) -> ApiError {
    error(StatusCode::BAD_REQUEST, message)
}

fn is_valid_handler(handler: &str) -> bool {
    let named = |part: &str| {
        !part.is_empty()
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    };
    handler.len() <= MAX_HANDLER_LENGTH
        && handler
            .rsplit_once('.')
            .is_some_and(|(module, function)| named(function) && module.split('/').all(named))
}

fn validate_env(env: &HashMap<String, String>) -> Result<(), ApiError> {
    for name in env.keys() {
        validate::env_name(name).map_err(bad_request)?;
        if name.starts_with(RESERVED_ENV_PREFIX) || name == PORT_VARIABLE {
            return Err(bad_request(
                "PORT and names starting with CSFX_ are reserved",
            ));
        }
    }
    let bytes: usize = env
        .iter()
        .map(|(name, value)| name.len() + value.len())
        .sum();
    if bytes > MAX_ENV_BYTES {
        return Err(bad_request("environment variables exceed 32 KiB"));
    }
    Ok(())
}

fn validate_settings(
    runtime: FunctionRuntime,
    settings: &FunctionSettings,
) -> Result<(), ApiError> {
    if !MEMORY_MIB.contains(&settings.memory_mib) {
        return Err(bad_request("memory_mib must be between 128 and 8192"));
    }
    if !TIMEOUT_SECONDS.contains(&settings.timeout_seconds) {
        return Err(bad_request("timeout_seconds must be between 1 and 900"));
    }
    if !(1..=MAX_INSTANCES).contains(&settings.max_instances) {
        return Err(bad_request("max_instances must be between 1 and 100"));
    }
    if !(0..=settings.max_instances).contains(&settings.min_instances) {
        return Err(bad_request(
            "min_instances must be between 0 and max_instances",
        ));
    }
    match (runtime, settings.handler.as_deref()) {
        (FunctionRuntime::Image, None) => {}
        (FunctionRuntime::Image, Some(_)) => {
            return Err(bad_request("image functions do not use a handler"))
        }
        (_, Some(handler)) if is_valid_handler(handler) => {}
        _ => return Err(bad_request("handler must look like file.function")),
    }
    validate_env(&settings.env_vars)
}

pub(super) async fn load(
    state: &AppState,
    group_id: Uuid,
    function_id: Uuid,
) -> Result<functions::Model, ApiError> {
    ensure_group(state, group_id).await?;
    functions::Entity::find_by_id(function_id)
        .filter(functions::Column::ResourceGroupId.eq(group_id))
        .one(&state.db_conn)
        .await
        .map_err(internal)?
        .ok_or_else(|| error(StatusCode::NOT_FOUND, "function not found"))
}

fn stored_env(function: &functions::Model) -> Result<HashMap<String, String>, ApiError> {
    env_secrets::open_map(&function.env_vars, &env_secrets::function_env(function.id))
        .map_err(internal)
}

pub(super) async fn authorize_secrets(
    state: &AppState,
    claims: &Claims,
    group_id: Uuid,
    submitted: &HashMap<String, String>,
    stored: Option<&functions::Model>,
) -> Result<(), ApiError> {
    let submitted = json!(submitted);
    workload_secrets::reject_malformed_refs(&submitted).map_err(secret_ref_error)?;
    let bound = match stored {
        Some(function) => workload_secrets::refs_in_env(&json!(stored_env(function)?)),
        None => Vec::new(),
    };
    workload_secrets::authorize(
        state,
        claims,
        Some(group_id),
        &workload_secrets::refs_in_env(&submitted),
        &bound,
        true,
    )
    .await
    .map_err(secret_ref_error)
}

fn seal(function_id: Uuid, env: &HashMap<String, String>) -> Result<Value, ApiError> {
    env_secrets::seal_map(env, &env_secrets::function_env(function_id)).map_err(internal)
}

async fn list_functions(
    CanViewResourceGroups(_claims): CanViewResourceGroups,
    State(state): State<AppState>,
    Path(group_id): Path<Uuid>,
) -> Result<Json<Vec<FunctionResponse>>, ApiError> {
    ensure_group(&state, group_id).await?;
    let functions = functions::Entity::find()
        .filter(functions::Column::ResourceGroupId.eq(group_id))
        .order_by_asc(functions::Column::Name)
        .all(&state.db_conn)
        .await
        .map_err(internal)?;
    Ok(Json(functions.into_iter().map(Into::into).collect()))
}

async fn create_function(
    CanManageResourceGroups(claims): CanManageResourceGroups,
    State(state): State<AppState>,
    Path(group_id): Path<Uuid>,
    Json(request): Json<CreateFunctionRequest>,
) -> Result<(StatusCode, Json<FunctionResponse>), ApiError> {
    ensure_group(&state, group_id).await?;
    validate::site_name(&request.name).map_err(bad_request)?;
    let settings = request.settings;
    validate_settings(request.runtime, &settings)?;
    if env_secrets::contains_mask(&settings.env_vars) {
        return Err(bad_request("masked values need a stored function"));
    }
    authorize_secrets(&state, &claims, group_id, &settings.env_vars, None).await?;
    let id = Uuid::new_v4();
    let now = Utc::now().naive_utc();
    let function = functions::ActiveModel {
        id: Set(id),
        resource_group_id: Set(group_id),
        name: Set(request.name),
        runtime: Set(request.runtime.as_str().to_string()),
        handler: Set(settings.handler),
        memory_mib: Set(settings.memory_mib),
        timeout_seconds: Set(settings.timeout_seconds),
        min_instances: Set(settings.min_instances),
        max_instances: Set(settings.max_instances),
        env_vars: Set(seal(id, &settings.env_vars)?),
        current_version_id: Set(None),
        revision_id: Set(Uuid::new_v4()),
        secret_versions: Set(None),
        created_at: Set(now),
        updated_at: Set(now),
    }
    .insert(&state.db_conn)
    .await
    .map_err(|failure| match failure.sql_err() {
        Some(SqlErr::UniqueConstraintViolation(_)) => {
            error(StatusCode::CONFLICT, "a function with this name exists")
        }
        _ => internal(failure),
    })?;
    tracing::info!(user_id = %claims.user_id, function_id = %id, "function created");
    Ok((StatusCode::CREATED, Json(function.into())))
}

async fn get_function(
    CanViewResourceGroups(_claims): CanViewResourceGroups,
    State(state): State<AppState>,
    Path((group_id, function_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<FunctionResponse>, ApiError> {
    Ok(Json(load(&state, group_id, function_id).await?.into()))
}

async fn update_function(
    CanManageResourceGroups(claims): CanManageResourceGroups,
    State(state): State<AppState>,
    Path((group_id, function_id)): Path<(Uuid, Uuid)>,
    Json(settings): Json<FunctionSettings>,
) -> Result<Json<FunctionResponse>, ApiError> {
    let function = load(&state, group_id, function_id).await?;
    let runtime = FunctionRuntime::parse(&function.runtime)
        .ok_or_else(|| internal("stored function runtime is unknown"))?;
    let env = env_secrets::restore_masked(settings.env_vars.clone(), &stored_env(&function)?);
    let settings = FunctionSettings {
        env_vars: env,
        ..settings
    };
    validate_settings(runtime, &settings)?;
    authorize_secrets(
        &state,
        &claims,
        group_id,
        &settings.env_vars,
        Some(&function),
    )
    .await?;
    let updated = functions::ActiveModel {
        id: Set(function_id),
        handler: Set(settings.handler),
        memory_mib: Set(settings.memory_mib),
        timeout_seconds: Set(settings.timeout_seconds),
        min_instances: Set(settings.min_instances),
        max_instances: Set(settings.max_instances),
        env_vars: Set(seal(function_id, &settings.env_vars)?),
        revision_id: Set(Uuid::new_v4()),
        secret_versions: Set(None),
        updated_at: Set(Utc::now().naive_utc()),
        ..Default::default()
    }
    .update(&state.db_conn)
    .await
    .map_err(internal)?;
    tracing::info!(user_id = %claims.user_id, function_id = %function_id, "function updated");
    Ok(Json(updated.into()))
}

async fn delete_function(
    CanManageResourceGroups(claims): CanManageResourceGroups,
    State(state): State<AppState>,
    Path((group_id, function_id)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    let function = load(&state, group_id, function_id).await?;
    functions::Entity::delete_by_id(function.id)
        .exec(&state.db_conn)
        .await
        .map_err(internal)?;
    tracing::info!(user_id = %claims.user_id, function_id = %function_id, "function deleted");
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
struct InvokeRequest {
    #[serde(default = "default_method")]
    method: String,
    #[serde(default = "default_path")]
    path: String,
    #[serde(default)]
    headers: HashMap<String, String>,
    #[serde(default)]
    body: String,
}

fn default_method() -> String {
    "POST".to_string()
}

fn default_path() -> String {
    "/".to_string()
}

#[derive(Debug, Serialize)]
struct InvokeResponse {
    request_id: Uuid,
    status: u16,
    headers: HashMap<String, String>,
    body: String,
    is_base64: bool,
    logs: String,
    cold_start: bool,
    duration_ms: u64,
}

fn parse_call(request: InvokeRequest) -> Option<Call> {
    let path_and_query: axum::http::uri::PathAndQuery = request.path.parse().ok()?;
    request.path.starts_with('/').then_some(())?;
    let mut headers = HeaderMap::new();
    for (name, value) in &request.headers {
        headers.insert(
            name.parse::<HeaderName>().ok()?,
            HeaderValue::from_str(value).ok()?,
        );
    }
    headers.remove(axum::http::header::CONTENT_LENGTH);
    Some(Call {
        method: request.method.parse::<Method>().ok()?,
        path_and_query: path_and_query.to_string(),
        headers,
        body: request.body.into(),
    })
}

async fn describe_reply(
    request_id: Uuid,
    started: Instant,
    reply: reqwest::Response,
) -> Result<InvokeResponse, ApiError> {
    let status = reply.status().as_u16();
    let logs = log_of(reply.headers());
    let cold_start = reply.headers().contains_key(COLD_START_HEADER);
    let headers = forwardable(reply.headers())
        .iter()
        .map(|(name, value)| {
            let value = String::from_utf8_lossy(value.as_bytes()).into_owned();
            (name.to_string(), value)
        })
        .collect();
    let bytes = reply.bytes().await.map_err(|failure| {
        tracing::warn!(request_id = %request_id, error = %failure, "function reply was cut off");
        error(StatusCode::BAD_GATEWAY, "the function reply was cut off")
    })?;
    let (body, is_base64) = match std::str::from_utf8(&bytes) {
        Ok(text) => (text.to_string(), false),
        Err(_) => (STANDARD.encode(&bytes), true),
    };
    Ok(InvokeResponse {
        request_id,
        status,
        headers,
        body,
        is_base64,
        logs,
        cold_start,
        duration_ms: started.elapsed().as_millis() as u64,
    })
}

fn describe_failure(request_id: Uuid, failure: DispatchError) -> ApiError {
    tracing::warn!(request_id = %request_id, error = ?failure, "function invocation failed");
    let body = json!({
        "error": failure.to_string(),
        "request_id": request_id,
        "logs": failure.log(),
    });
    (failure.status(), Json(body))
}

async fn invoke_function(
    CanManageResourceGroups(claims): CanManageResourceGroups,
    State(state): State<AppState>,
    Path((group_id, function_id)): Path<(Uuid, Uuid)>,
    Json(request): Json<InvokeRequest>,
) -> Result<Json<InvokeResponse>, ApiError> {
    let function = load(&state, group_id, function_id).await?;
    let call =
        parse_call(request).ok_or_else(|| bad_request("method, path or headers are invalid"))?;
    let request_id = Uuid::new_v4();
    tracing::info!(user_id = %claims.user_id, function_id = %function_id, request_id = %request_id, "function invoked by user");
    let started = Instant::now();
    let reply = dispatch::invoke(&state, &function, &call, request_id)
        .await
        .map_err(|failure| describe_failure(request_id, failure))?;
    describe_reply(request_id, started, reply).await.map(Json)
}

pub fn functions_routes() -> Router<AppState> {
    let function = "/resource-groups/{group_id}/functions/{function_id}";
    Router::new()
        .route(
            "/resource-groups/{group_id}/functions",
            get(list_functions).post(create_function),
        )
        .route(
            function,
            get(get_function)
                .put(update_function)
                .delete(delete_function),
        )
        .route(
            &format!("{function}/invoke"),
            post(invoke_function).layer(DefaultBodyLimit::max(MAX_PAYLOAD_BYTES)),
        )
        .merge(function_versions::routes(function))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(handler: Option<&str>) -> FunctionSettings {
        let mut settings: FunctionSettings = serde_json::from_value(json!({})).unwrap();
        settings.handler = handler.map(str::to_string);
        settings
    }

    #[test]
    fn handlers_name_a_file_inside_the_code() {
        for valid in ["index.handler", "src/api/index.handler", "a-b.c_d"] {
            assert!(is_valid_handler(valid), "{valid}");
        }
        for invalid in [
            "index",
            ".handler",
            "../x.handler",
            "/etc/x.y",
            "a..b",
            "a b.c",
            "a.b.c",
        ] {
            assert!(!is_valid_handler(invalid), "{invalid}");
        }
    }

    #[test]
    fn settings_are_checked_against_the_runtime() {
        let node = FunctionRuntime::Nodejs;
        assert!(validate_settings(node, &settings(Some("index.handler"))).is_ok());
        assert!(validate_settings(node, &settings(None)).is_err());
        assert!(validate_settings(FunctionRuntime::Image, &settings(None)).is_ok());
        assert!(validate_settings(FunctionRuntime::Image, &settings(Some("a.b"))).is_err());

        let mut limits = settings(Some("index.handler"));
        limits.min_instances = 11;
        assert!(validate_settings(node, &limits).is_err());
        limits.min_instances = 0;
        limits.memory_mib = 64;
        assert!(validate_settings(node, &limits).is_err());
    }

    #[test]
    fn reserved_and_oversized_environments_are_rejected() {
        let env = |name: &str, value: String| HashMap::from([(name.to_string(), value)]);
        assert!(validate_env(&env("DB_URL", "x".to_string())).is_ok());
        assert!(validate_env(&env("PORT", "1".to_string())).is_err());
        assert!(validate_env(&env("CSFX_FUNCTION_HANDLER", "x".to_string())).is_err());
        assert!(validate_env(&env("BIG", "x".repeat(MAX_ENV_BYTES))).is_err());
    }

    #[test]
    fn test_calls_need_an_absolute_path_and_clean_headers() {
        let call = |value: Value| parse_call(serde_json::from_value(value).unwrap());
        assert_eq!(call(json!({})).unwrap().method, Method::POST);
        assert!(call(json!({ "path": "http://evil/" })).is_none());
        assert!(call(json!({ "headers": { "a": "b\r\nc: d" } })).is_none());
    }
}
