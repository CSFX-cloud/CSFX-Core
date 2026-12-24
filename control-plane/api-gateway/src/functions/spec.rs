use base64::{engine::general_purpose::STANDARD, Engine};
use csfx_agent_api::functions::{FunctionRuntime, FunctionSpec};
use entity::entities::{function_versions, functions};
use sea_orm::EntityTrait;
use serde_json::{json, Value};
use shared::env_secrets;

use super::dispatch::DispatchError;
use crate::{workload_secrets, AppState};

const HANDLER_VARIABLE: &str = "CSFX_FUNCTION_HANDLER";

pub async fn load(
    state: &AppState,
    function: &functions::Model,
) -> Result<FunctionSpec, DispatchError> {
    let version_id = function
        .current_version_id
        .ok_or(DispatchError::NotDeployed)?;
    let version = function_versions::Entity::find_by_id(version_id)
        .one(&state.db_conn)
        .await?
        .ok_or(DispatchError::NotDeployed)?;
    let stored = env_secrets::open(&function.env_vars, &env_secrets::function_env(function.id))
        .map_err(|error| DispatchError::Environment(error.to_string()))?;
    let mut env = workload_secrets::resolve_entries(
        state,
        &format!("function:{}", function.id),
        function.resource_group_id,
        stored.as_object().cloned().unwrap_or_default(),
        false,
    )
    .await
    .map_err(|error| DispatchError::Environment(error.to_string()))?;
    if let Some(handler) = &function.handler {
        env.insert(HANDLER_VARIABLE.to_string(), json!(handler));
    }
    let runtime = FunctionRuntime::parse(&function.runtime).ok_or(DispatchError::NotDeployed)?;
    Ok(FunctionSpec {
        runtime,
        image: version.image,
        code_base64: version.code.map(|code| STANDARD.encode(code)),
        env: serde_json::from_value(Value::Object(env))
            .map_err(|error| DispatchError::Environment(error.to_string()))?,
        memory_mib: function.memory_mib.unsigned_abs(),
        timeout_seconds: function.timeout_seconds.unsigned_abs(),
    })
}
