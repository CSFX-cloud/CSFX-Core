use chrono::Utc;
use entity::entities::system_settings;
use entity::SystemSettings;
use sea_orm::sea_query::OnConflict;
use sea_orm::{ActiveValue::Set, ConnectionTrait, DbErr, EntityTrait};
use serde_json::json;

pub const MASTERS_SCHEDULABLE_KEY: &str = "scheduling.masters_schedulable";

pub async fn masters_schedulable(db: &impl ConnectionTrait) -> Result<bool, DbErr> {
    let setting = SystemSettings::find_by_id(MASTERS_SCHEDULABLE_KEY)
        .one(db)
        .await?;
    Ok(setting.and_then(|row| row.value.as_bool()).unwrap_or(false))
}

pub async fn set_masters_schedulable(
    db: &impl ConnectionTrait,
    enabled: bool,
) -> Result<(), DbErr> {
    let setting = system_settings::ActiveModel {
        key: Set(MASTERS_SCHEDULABLE_KEY.to_string()),
        value: Set(json!(enabled)),
        updated_at: Set(Utc::now().fixed_offset()),
    };
    SystemSettings::insert(setting)
        .on_conflict(
            OnConflict::column(system_settings::Column::Key)
                .update_columns([
                    system_settings::Column::Value,
                    system_settings::Column::UpdatedAt,
                ])
                .to_owned(),
        )
        .exec(db)
        .await?;
    Ok(())
}
