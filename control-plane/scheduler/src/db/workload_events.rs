use chrono::{DateTime, Utc};
use entity::entities::workload_events;
use sea_orm::{ColumnTrait, DatabaseConnection, DbErr, EntityTrait, QueryFilter, QueryOrder};
use serde::Serialize;
use uuid::Uuid;

#[derive(Debug, Serialize)]
pub struct WorkloadEvent {
    pub status: String,
    pub reason: Option<String>,
    pub created_at: DateTime<Utc>,
}

pub async fn newest_first(
    db: &DatabaseConnection,
    workload_id: Uuid,
) -> Result<Vec<WorkloadEvent>, DbErr> {
    let rows = workload_events::Entity::find()
        .filter(workload_events::Column::WorkloadId.eq(workload_id))
        .order_by_desc(workload_events::Column::Id)
        .all(db)
        .await?;
    Ok(rows
        .into_iter()
        .map(|row| WorkloadEvent {
            status: row.status,
            reason: row.reason,
            created_at: row.created_at.and_utc(),
        })
        .collect())
}
