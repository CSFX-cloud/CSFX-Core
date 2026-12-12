use chrono::Utc;
use entity::entities::system_settings;
use entity::SystemSettings;
use sea_orm::sea_query::OnConflict;
use sea_orm::{ActiveValue::Set, ConnectionTrait, DbErr, EntityTrait};
use serde_json::Value;

pub async fn read(db: &impl ConnectionTrait, key: &str) -> Result<Option<Value>, DbErr> {
    let setting = SystemSettings::find_by_id(key).one(db).await?;
    Ok(setting.map(|row| row.value))
}

pub async fn write(db: &impl ConnectionTrait, key: &str, value: Value) -> Result<(), DbErr> {
    let setting = system_settings::ActiveModel {
        key: Set(key.to_string()),
        value: Set(value),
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
