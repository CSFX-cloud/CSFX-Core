use crate::settings_store;
use sea_orm::{ConnectionTrait, DbErr};
use serde_json::json;

pub const MASTERS_SCHEDULABLE_KEY: &str = "scheduling.masters_schedulable";

pub async fn masters_schedulable(db: &impl ConnectionTrait) -> Result<bool, DbErr> {
    let value = settings_store::read(db, MASTERS_SCHEDULABLE_KEY).await?;
    Ok(value.and_then(|value| value.as_bool()).unwrap_or(false))
}

pub async fn set_masters_schedulable(
    db: &impl ConnectionTrait,
    enabled: bool,
) -> Result<(), DbErr> {
    settings_store::write(db, MASTERS_SCHEDULABLE_KEY, json!(enabled)).await
}
