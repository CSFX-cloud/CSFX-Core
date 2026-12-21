use chrono::Utc;
use entity::entities::workloads;
use sea_orm::{
    sea_query::NullOrdering, ColumnTrait, Condition, ConnectionTrait, DatabaseConnection,
    DbBackend, DbErr, EntityTrait, Order, QueryFilter, QueryOrder, QuerySelect, Statement,
};
use uuid::Uuid;

use super::placement_spec::PlacementSpec;
use crate::models::workload::{Named, WorkloadStatus};

const RETRY_BATCH_SIZE: u64 = 1000;
const BASE_BACKOFF_SECONDS: i32 = 5;
const MAX_BACKOFF_SECONDS: i32 = 60;

pub struct Unplaced {
    pub workload_id: Uuid,
    pub reason: Option<String>,
}

pub async fn get_due(db: &DatabaseConnection) -> Result<Vec<PlacementSpec>, DbErr> {
    workloads::Entity::find()
        .filter(workloads::Column::Status.eq(WorkloadStatus::Pending.name()))
        .filter(workloads::Column::AssignedAgentId.is_null())
        .filter(
            Condition::any()
                .add(workloads::Column::NextAttemptAt.is_null())
                .add(workloads::Column::NextAttemptAt.lte(Utc::now().naive_utc())),
        )
        .order_by_with_nulls(
            workloads::Column::NextAttemptAt,
            Order::Asc,
            NullOrdering::First,
        )
        .order_by_asc(workloads::Column::CreatedAt)
        .limit(RETRY_BATCH_SIZE)
        .into_partial_model()
        .all(db)
        .await
}

pub async fn defer(db: &DatabaseConnection, unplaced: &[Unplaced]) -> Result<(), DbErr> {
    if unplaced.is_empty() {
        return Ok(());
    }
    let mut values: Vec<sea_orm::Value> = vec![
        Utc::now().naive_utc().into(),
        BASE_BACKOFF_SECONDS.into(),
        MAX_BACKOFF_SECONDS.into(),
    ];
    let rows = unplaced
        .iter()
        .map(|entry| {
            values.push(entry.workload_id.into());
            values.push(entry.reason.clone().into());
            let last = values.len();
            format!("(${}::uuid, ${}::text)", last - 1, last)
        })
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!(
        "UPDATE workloads AS w SET status_reason = COALESCE(v.reason, w.status_reason), \
         placement_attempts = w.placement_attempts + 1, \
         next_attempt_at = $1::timestamp + INTERVAL '1 second' \
         * LEAST($2::int * POWER(2, LEAST(w.placement_attempts, 16)), $3::int) \
         FROM (VALUES {rows}) AS v(id, reason) \
         WHERE w.id = v.id AND w.assigned_agent_id IS NULL"
    );
    db.execute(Statement::from_sql_and_values(
        DbBackend::Postgres,
        sql,
        values,
    ))
    .await?;
    Ok(())
}
