use entity::entities::workloads;
use shared::env_secrets::{self, EnvSecretError};
use std::collections::HashMap;
use uuid::Uuid;

pub(super) fn custom_error(error: EnvSecretError) -> sea_orm::DbErr {
    sea_orm::DbErr::Custom(error.to_string())
}

pub(super) fn sealed_env(
    id: Uuid,
    env: &HashMap<String, String>,
) -> Result<serde_json::Value, sea_orm::DbErr> {
    env_secrets::seal_map(env, &env_secrets::workload_env(id)).map_err(custom_error)
}

pub(super) fn masked_env(
    id: Uuid,
    stored: Option<&serde_json::Value>,
) -> Option<HashMap<String, String>> {
    let redacted = env_secrets::redact(stored?, &env_secrets::workload_env(id))?;
    serde_json::from_value(redacted).ok()
}

pub(crate) fn merged_env(
    id: Uuid,
    submitted: &HashMap<String, String>,
    stored: Option<&serde_json::Value>,
) -> Result<HashMap<String, String>, sea_orm::DbErr> {
    if !env_secrets::contains_mask(submitted) {
        return Ok(submitted.clone());
    }
    let current = stored
        .map(|value| env_secrets::open_map(value, &env_secrets::workload_env(id)))
        .transpose()
        .map_err(custom_error)?
        .unwrap_or_default();
    Ok(env_secrets::restore_masked(submitted.clone(), &current))
}

pub fn redacted(mut model: workloads::Model) -> workloads::Model {
    model.env_vars = model
        .env_vars
        .as_ref()
        .and_then(|stored| env_secrets::redact(stored, &env_secrets::workload_env(model.id)));
    model
}
