use crate::settings_store;
use sea_orm::{ConnectionTrait, DbErr};
use serde_json::json;

pub const OSD_FILE_MAX_BYTES_KEY: &str = "storage.ceph_osd_file_max_bytes";

pub async fn osd_file_max_bytes(db: &impl ConnectionTrait) -> Result<Option<u64>, DbErr> {
    let value = settings_store::read(db, OSD_FILE_MAX_BYTES_KEY).await?;
    Ok(value.and_then(|value| value.as_u64()))
}

pub async fn set_osd_file_max_bytes(
    db: &impl ConnectionTrait,
    bytes: Option<u64>,
) -> Result<(), DbErr> {
    settings_store::write(db, OSD_FILE_MAX_BYTES_KEY, json!(bytes)).await
}
