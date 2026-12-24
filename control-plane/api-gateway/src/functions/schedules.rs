use chrono::{NaiveDateTime, Utc};
use croner::parser::{CronParser, Seconds, Year};
use entity::entities::function_schedules;
use sea_orm::sea_query::{LockBehavior, LockType};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DatabaseConnection, DbErr, EntityTrait,
    QueryFilter, QueryOrder, QuerySelect, Set, TransactionTrait,
};

use super::{history::Source, jobs};

const BATCH_ROWS: u64 = 100;

pub fn next_run(expression: &str, after: NaiveDateTime) -> Option<NaiveDateTime> {
    CronParser::builder()
        .seconds(Seconds::Disallowed)
        .year(Year::Disallowed)
        .build()
        .parse(expression)
        .ok()?
        .find_next_occurrence(&after, false)
        .ok()
}

pub async fn enqueue_due(db: &DatabaseConnection) -> Result<(), DbErr> {
    let transaction = db.begin().await?;
    let now = Utc::now().naive_utc();
    let due = function_schedules::Entity::find()
        .filter(function_schedules::Column::Enabled.eq(true))
        .filter(function_schedules::Column::NextRunAt.lte(now))
        .order_by_asc(function_schedules::Column::NextRunAt)
        .limit(BATCH_ROWS)
        .lock_with_behavior(LockType::Update, LockBehavior::SkipLocked)
        .all(&transaction)
        .await?;
    for schedule in due {
        fire(&transaction, schedule, now).await?;
    }
    transaction.commit().await
}

async fn fire(
    db: &impl ConnectionTrait,
    schedule: function_schedules::Model,
    now: NaiveDateTime,
) -> Result<(), DbErr> {
    if jobs::is_queue_full(db, schedule.function_id).await? {
        tracing::warn!(schedule_id = %schedule.id, function_id = %schedule.function_id, "scheduled run skipped, the queue is full");
    } else {
        jobs::enqueue(
            db,
            schedule.function_id,
            Source::Schedule,
            schedule.request.clone(),
        )
        .await?;
    }
    let next = next_run(&schedule.expression, now);
    function_schedules::ActiveModel {
        id: Set(schedule.id),
        enabled: Set(next.is_some()),
        next_run_at: Set(next.unwrap_or(now)),
        last_run_at: Set(Some(now)),
        ..Default::default()
    }
    .update(db)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schedules_use_five_fields_and_must_occur() {
        let after = "2026-01-01T10:07:30".parse().unwrap();
        let next = |expression| next_run(expression, after).map(|time| time.to_string());
        assert_eq!(next("*/15 * * * *").unwrap(), "2026-01-01 10:15:00");
        assert_eq!(next("0 3 * * MON").unwrap(), "2026-01-05 03:00:00");
        for invalid in ["", "* * * * * *", "61 * * * *", "0 0 30 2 *", "hello"] {
            assert_eq!(next(invalid), None, "{invalid}");
        }
    }
}
