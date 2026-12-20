use entity::{entities::system_settings, SystemSettings};
use sea_orm::{sea_query::OnConflict, ActiveValue::Set, ConnectionTrait, DbErr, EntityTrait};

pub async fn upsert(
    db: &impl ConnectionTrait,
    key: String,
    value: serde_json::Value,
) -> Result<(), DbErr> {
    let row = system_settings::ActiveModel {
        key: Set(key),
        value: Set(value),
        updated_at: Set(chrono::Utc::now().into()),
    };
    SystemSettings::insert(row)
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
