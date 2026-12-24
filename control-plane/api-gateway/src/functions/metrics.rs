use chrono::{NaiveDateTime, Utc};
use sea_orm::{DatabaseConnection, DbBackend, DbErr, FromQueryResult, Statement};
use serde::{Serialize, Serializer};
use uuid::Uuid;

const SERIES_BUCKETS: i64 = 48;
const SECONDS_PER_HOUR: i64 = 3600;

const TOTALS: &str = "
SELECT COUNT(*) AS invocations,
    COUNT(*) FILTER (WHERE status_code >= 500) AS errors,
    COUNT(*) FILTER (WHERE status_code = 429) AS throttled,
    COUNT(*) FILTER (WHERE cold_start) AS cold_starts,
    COALESCE(AVG(duration_ms), 0)::float8 AS average_ms,
    COALESCE(percentile_cont(0.95) WITHIN GROUP (ORDER BY duration_ms), 0)::float8 AS p95_ms,
    COALESCE(SUM(duration_ms / 1000.0 * memory_mib / 1024.0), 0)::float8 AS gb_seconds
FROM function_invocations WHERE function_id = $1 AND created_at >= $2";

const SERIES: &str = "
SELECT bucket AS start,
    COUNT(i.id) AS invocations,
    COUNT(i.id) FILTER (WHERE i.status_code >= 500) AS errors,
    COALESCE(AVG(i.duration_ms), 0)::float8 AS average_ms
FROM generate_series($2::timestamp, $2::timestamp + $3::interval * ($4 - 1), $3::interval) AS bucket
LEFT JOIN function_invocations i
    ON i.function_id = $1 AND i.created_at >= bucket AND i.created_at < bucket + $3::interval
GROUP BY bucket ORDER BY bucket";

#[derive(Debug, Serialize, FromQueryResult)]
pub struct Totals {
    invocations: i64,
    errors: i64,
    throttled: i64,
    cold_starts: i64,
    average_ms: f64,
    p95_ms: f64,
    gb_seconds: f64,
}

#[derive(Debug, Serialize, FromQueryResult)]
pub struct Point {
    #[serde(serialize_with = "as_utc")]
    start: NaiveDateTime,
    invocations: i64,
    errors: i64,
    average_ms: f64,
}

#[derive(Debug, Serialize)]
pub struct Metrics {
    hours: i64,
    totals: Totals,
    series: Vec<Point>,
}

fn as_utc<S: Serializer>(time: &NaiveDateTime, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&time.and_utc().to_rfc3339())
}

pub async fn load(
    db: &DatabaseConnection,
    function_id: Uuid,
    hours: i64,
) -> Result<Metrics, DbErr> {
    let since = Utc::now().naive_utc() - chrono::Duration::hours(hours);
    let step = format!("{} seconds", hours * SECONDS_PER_HOUR / SERIES_BUCKETS);
    let totals = Statement::from_sql_and_values(
        DbBackend::Postgres,
        TOTALS,
        [function_id.into(), since.into()],
    );
    let series = Statement::from_sql_and_values(
        DbBackend::Postgres,
        SERIES,
        [
            function_id.into(),
            since.into(),
            step.into(),
            SERIES_BUCKETS.into(),
        ],
    );
    Ok(Metrics {
        hours,
        totals: Totals::find_by_statement(totals)
            .one(db)
            .await?
            .ok_or_else(|| DbErr::RecordNotFound("function totals".to_string()))?,
        series: Point::find_by_statement(series).all(db).await?,
    })
}
