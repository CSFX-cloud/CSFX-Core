use std::sync::Arc;
use std::time::Duration;

use chrono::{NaiveDateTime, Utc};
use entity::entities::{function_jobs, functions};
use sea_orm::sea_query::Expr;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbBackend, DbErr, EntityTrait, PaginatorTrait,
    QueryFilter, Set, Statement,
};
use serde_json::Value;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::time::{interval, MissedTickBehavior};
use uuid::Uuid;

use super::{
    dispatch::DispatchError,
    history::{self, Origin, Source},
    request::FunctionRequest,
    schedules,
};
use crate::AppState;

pub const DEAD: &str = "dead";
pub const QUEUED: &str = "queued";
const POLL_INTERVAL: Duration = Duration::from_secs(1);
const PARALLEL_JOBS: usize = 32;
const MAX_PENDING_JOBS: u64 = 1000;
const MAX_ATTEMPTS: i32 = 3;
const RETRY_SECONDS: i64 = 30;
const RETRY_FACTOR: i64 = 4;
const MAX_THROTTLED_HOURS: i64 = 6;

const CLAIM: &str = "
WITH ranked AS (
    SELECT id, row_number() OVER (PARTITION BY function_id ORDER BY due_at, id) AS position
    FROM function_jobs WHERE status <> 'dead' AND due_at <= $1
), running AS (
    SELECT function_id, COUNT(*) AS active FROM function_jobs
    WHERE status = 'running' AND due_at > $1 GROUP BY function_id
), picked AS (
    SELECT job.id FROM function_jobs job
    JOIN ranked ON ranked.id = job.id
    LEFT JOIN running ON running.function_id = job.function_id
    WHERE ranked.position + COALESCE(running.active, 0) <= 8
        AND job.status <> 'dead' AND job.due_at <= $1
    ORDER BY job.due_at LIMIT $2 FOR UPDATE OF job SKIP LOCKED
)
UPDATE function_jobs job
SET status = 'running', attempts = job.attempts + 1,
    due_at = $1 + make_interval(secs => function.timeout_seconds + 300)
FROM picked, functions function
WHERE job.id = picked.id AND function.id = job.function_id
RETURNING job.*";

#[derive(Debug, PartialEq, Eq)]
enum Next {
    Done,
    Retry { after_seconds: i64, counted: bool },
    Bury,
}

fn next_step(result: &Result<u16, DispatchError>, attempts: i32, age_hours: i64) -> Next {
    match result {
        Ok(status) if *status < 500 => Next::Done,
        Err(DispatchError::LimitReached | DispatchError::NoCapacity) => {
            if age_hours >= MAX_THROTTLED_HOURS {
                return Next::Bury;
            }
            Next::Retry {
                after_seconds: RETRY_SECONDS,
                counted: false,
            }
        }
        _ if attempts >= MAX_ATTEMPTS => Next::Bury,
        _ => Next::Retry {
            after_seconds: RETRY_SECONDS * RETRY_FACTOR.pow(attempts.max(1).unsigned_abs() - 1),
            counted: true,
        },
    }
}

pub async fn is_queue_full(db: &impl ConnectionTrait, function_id: Uuid) -> Result<bool, DbErr> {
    let pending = function_jobs::Entity::find()
        .filter(function_jobs::Column::FunctionId.eq(function_id))
        .filter(function_jobs::Column::Status.ne(DEAD))
        .count(db)
        .await?;
    Ok(pending >= MAX_PENDING_JOBS)
}

pub async fn enqueue(
    db: &impl ConnectionTrait,
    function_id: Uuid,
    source: Source,
    sealed_request: Value,
) -> Result<Uuid, DbErr> {
    let id = Uuid::new_v4();
    let now = Utc::now().naive_utc();
    function_jobs::ActiveModel {
        id: Set(id),
        function_id: Set(function_id),
        source: Set(source.as_str().to_string()),
        request: Set(sealed_request),
        status: Set(QUEUED.to_string()),
        attempts: Set(0),
        due_at: Set(now),
        last_error: Set(None),
        created_at: Set(now),
    }
    .insert(db)
    .await?;
    Ok(id)
}

pub fn spawn(state: AppState) {
    tokio::spawn(async move {
        let slots = Arc::new(Semaphore::new(PARALLEL_JOBS));
        let mut tick = interval(POLL_INTERVAL);
        tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            if let Err(error) = schedules::enqueue_due(&state.db_conn).await {
                tracing::error!(error = %error, "enqueueing scheduled functions failed");
            }
            if let Err(error) = run_due(&state, &slots).await {
                tracing::error!(error = %error, "claiming function jobs failed");
            }
        }
    });
}

async fn run_due(state: &AppState, slots: &Arc<Semaphore>) -> Result<(), DbErr> {
    let free = slots.available_permits();
    if free == 0 {
        return Ok(());
    }
    for job in claim(&state.db_conn, free as i64).await? {
        let Ok(slot) = slots.clone().acquire_owned().await else {
            return Ok(());
        };
        tokio::spawn(run_in_slot(state.clone(), job, slot));
    }
    Ok(())
}

pub async fn claim(
    db: &impl ConnectionTrait,
    limit: i64,
) -> Result<Vec<function_jobs::Model>, DbErr> {
    let now = Utc::now().naive_utc();
    let statement =
        Statement::from_sql_and_values(DbBackend::Postgres, CLAIM, [now.into(), limit.into()]);
    function_jobs::Entity::find()
        .from_raw_sql(statement)
        .all(db)
        .await
}

async fn run_in_slot(state: AppState, job: function_jobs::Model, _slot: OwnedSemaphorePermit) {
    let id = job.id;
    if let Err(error) = run(&state, job).await {
        tracing::error!(job_id = %id, error = %error, "updating the function job failed");
    }
}

pub async fn run(state: &AppState, job: function_jobs::Model) -> Result<(), DbErr> {
    let result = match functions::Entity::find_by_id(job.function_id)
        .one(&state.db_conn)
        .await?
    {
        Some(_) if job.attempts > MAX_ATTEMPTS => Err(DispatchError::Interrupted),
        Some(function) => deliver(state, &function, &job).await,
        None => return Ok(()),
    };
    let now = Utc::now().naive_utc();
    let next = next_step(&result, job.attempts, (now - job.created_at).num_hours());
    let reason = match result {
        Ok(status) => format!("the function answered with status {status}"),
        Err(failure) => failure.to_string(),
    };
    settle(&state.db_conn, &job, next, reason, now).await
}

async fn deliver(
    state: &AppState,
    function: &functions::Model,
    job: &function_jobs::Model,
) -> Result<u16, DispatchError> {
    let call = FunctionRequest::open(&job.request, function.id)
        .map_err(|error| DispatchError::Environment(error.to_string()))?
        .call()
        .ok_or_else(|| DispatchError::Environment("stored request is invalid".to_string()))?;
    let origin = Origin {
        source: &job.source,
        job_id: Some(job.id),
    };
    let reply = history::invoke(state, function, &call, Uuid::new_v4(), origin).await?;
    Ok(reply.status().as_u16())
}

async fn settle(
    db: &impl ConnectionTrait,
    job: &function_jobs::Model,
    next: Next,
    reason: String,
    now: NaiveDateTime,
) -> Result<(), DbErr> {
    let owned = function_jobs::Column::Id
        .eq(job.id)
        .and(function_jobs::Column::Attempts.eq(job.attempts));
    let (status, attempts, due_at) = match next {
        Next::Done => {
            function_jobs::Entity::delete_many()
                .filter(owned)
                .exec(db)
                .await?;
            return Ok(());
        }
        Next::Retry {
            after_seconds,
            counted,
        } => (
            QUEUED,
            job.attempts - i32::from(!counted),
            now + chrono::Duration::seconds(after_seconds),
        ),
        Next::Bury => {
            tracing::warn!(job_id = %job.id, function_id = %job.function_id, reason, "function job gave up");
            (DEAD, job.attempts, now)
        }
    };
    function_jobs::Entity::update_many()
        .col_expr(function_jobs::Column::Status, Expr::value(status))
        .col_expr(function_jobs::Column::Attempts, Expr::value(attempts))
        .col_expr(function_jobs::Column::DueAt, Expr::value(due_at))
        .col_expr(function_jobs::Column::LastError, Expr::value(reason))
        .filter(owned)
        .exec(db)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failures_are_retried_with_growing_pauses_and_then_buried() {
        let failed = || Err(DispatchError::Interrupted);
        let retry = |after_seconds| Next::Retry {
            after_seconds,
            counted: true,
        };
        assert_eq!(next_step(&Ok(204), 1, 0), Next::Done);
        assert_eq!(next_step(&Ok(404), 1, 0), Next::Done);
        assert_eq!(next_step(&Ok(500), 1, 0), retry(30));
        assert_eq!(next_step(&failed(), 2, 0), retry(120));
        assert_eq!(next_step(&failed(), 3, 0), Next::Bury);
    }

    #[test]
    fn throttled_jobs_wait_without_using_up_attempts() {
        let full = || Err(DispatchError::LimitReached);
        let waiting = Next::Retry {
            after_seconds: RETRY_SECONDS,
            counted: false,
        };
        assert_eq!(next_step(&full(), 3, 0), waiting);
        assert_eq!(next_step(&full(), 1, MAX_THROTTLED_HOURS), Next::Bury);
    }
}
