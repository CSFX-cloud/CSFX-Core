use chrono::{DateTime, NaiveDateTime, TimeZone, Utc};
use sea_orm::{DatabaseConnection, DbErr, FromQueryResult};
use serde::Serialize;
use std::collections::HashMap;

use super::filter::{like_pattern, services, window_clause, Params, SpanFilter};

const SERIES_BUCKETS: i64 = 48;
const MAX_ENDPOINTS: u32 = 200;
const MIN_BUCKET_SECONDS: i64 = 60;
const PERCENTILES: &str =
    "percentile_cont(0.5) WITHIN GROUP (ORDER BY duration_us) / 1000.0 AS p50_ms,
    percentile_cont(0.95) WITHIN GROUP (ORDER BY duration_us) / 1000.0 AS p95_ms,
    percentile_cont(0.99) WITHIN GROUP (ORDER BY duration_us) / 1000.0 AS p99_ms";

#[derive(Debug, Serialize, FromQueryResult)]
pub struct EndpointLatency {
    pub service: String,
    pub method: String,
    pub route: String,
    pub requests: i64,
    pub errors: i64,
    pub p50_ms: f64,
    pub p95_ms: f64,
    pub p99_ms: f64,
}

#[derive(Debug, Serialize)]
pub struct LatencyPoint {
    pub start: DateTime<Utc>,
    pub p50_ms: f64,
    pub p95_ms: f64,
    pub p99_ms: f64,
    pub requests: i64,
    pub errors: i64,
}

#[derive(Debug, Serialize)]
pub struct LatencyOverview {
    pub services: Vec<String>,
    pub series: Vec<LatencyPoint>,
    pub endpoints: Vec<EndpointLatency>,
}

#[derive(FromQueryResult)]
struct Bucket {
    bucket: NaiveDateTime,
    requests: i64,
    errors: i64,
    p50_ms: f64,
    p95_ms: f64,
    p99_ms: f64,
}

pub async fn overview(
    db: &DatabaseConnection,
    filter: &SpanFilter,
    now: NaiveDateTime,
) -> Result<LatencyOverview, DbErr> {
    let step = bucket_seconds(filter.from, now);
    Ok(LatencyOverview {
        services: services(db, filter).await?,
        series: fill_series(series(db, filter, step).await?, filter.from, step),
        endpoints: endpoints(db, filter).await?,
    })
}

fn endpoint_clause(params: &mut Params, filter: &SpanFilter) -> String {
    let mut clause = format!(
        "kind = 'server' AND http_route IS NOT NULL AND {}",
        window_clause(params, filter)
    );
    if let Some(service) = &filter.service {
        clause.push_str(&format!(" AND service = {}", params.bind(service.clone())));
    }
    if let Some(search) = &filter.search {
        clause.push_str(&format!(
            " AND http_route ILIKE {}",
            params.bind(like_pattern(search))
        ));
    }
    clause
}

async fn endpoints(
    db: &DatabaseConnection,
    filter: &SpanFilter,
) -> Result<Vec<EndpointLatency>, DbErr> {
    let mut params = Params::default();
    let clause = endpoint_clause(&mut params, filter);
    let sql = format!(
        "SELECT service, COALESCE(http_method, '') AS method, http_route AS route,
             COUNT(*) AS requests, COUNT(*) FILTER (WHERE error) AS errors, {PERCENTILES}
         FROM trace_spans WHERE {clause}
         GROUP BY service, http_method, http_route ORDER BY p95_ms DESC LIMIT {MAX_ENDPOINTS}"
    );
    EndpointLatency::find_by_statement(params.statement(db, sql))
        .all(db)
        .await
}

async fn series(
    db: &DatabaseConnection,
    filter: &SpanFilter,
    step: i64,
) -> Result<Vec<Bucket>, DbErr> {
    let mut params = Params::default();
    let clause = endpoint_clause(&mut params, filter);
    let sql = format!(
        "SELECT date_bin(CAST({} AS interval), start_time, {}) AS bucket,
             COUNT(*) AS requests, COUNT(*) FILTER (WHERE error) AS errors, {PERCENTILES}
         FROM trace_spans WHERE {clause} GROUP BY bucket ORDER BY bucket",
        params.bind(format!("{step} seconds")),
        params.bind(filter.from),
    );
    Bucket::find_by_statement(params.statement(db, sql))
        .all(db)
        .await
}

fn bucket_seconds(from: NaiveDateTime, now: NaiveDateTime) -> i64 {
    ((now - from).num_seconds() / SERIES_BUCKETS).max(MIN_BUCKET_SECONDS)
}

fn fill_series(buckets: Vec<Bucket>, from: NaiveDateTime, step: i64) -> Vec<LatencyPoint> {
    let by_start: HashMap<NaiveDateTime, Bucket> = buckets
        .into_iter()
        .map(|bucket| (bucket.bucket, bucket))
        .collect();
    (0..SERIES_BUCKETS)
        .map(|index| {
            let start = from + chrono::Duration::seconds(index * step);
            let bucket = by_start.get(&start);
            LatencyPoint {
                start: Utc.from_utc_datetime(&start),
                p50_ms: bucket.map_or(0.0, |bucket| bucket.p50_ms),
                p95_ms: bucket.map_or(0.0, |bucket| bucket.p95_ms),
                p99_ms: bucket.map_or(0.0, |bucket| bucket.p99_ms),
                requests: bucket.map_or(0, |bucket| bucket.requests),
                errors: bucket.map_or(0, |bucket| bucket.errors),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(hours: i64) -> NaiveDateTime {
        DateTime::from_timestamp(1_766_000_000 + hours * 3600, 0)
            .unwrap()
            .naive_utc()
    }

    #[test]
    fn buckets_split_the_window_but_never_go_below_a_minute() {
        assert_eq!(bucket_seconds(at(0), at(24)), 1800);
        assert_eq!(
            bucket_seconds(at(0), at(0) + chrono::Duration::minutes(5)),
            MIN_BUCKET_SECONDS
        );
    }

    #[test]
    fn missing_buckets_are_filled_with_empty_points() {
        let present = Bucket {
            bucket: at(1),
            requests: 4,
            errors: 1,
            p50_ms: 10.0,
            p95_ms: 20.0,
            p99_ms: 30.0,
        };
        let series = fill_series(vec![present], at(0), 3600);
        assert_eq!(series.len(), SERIES_BUCKETS as usize);
        assert_eq!(series[0].requests, 0);
        assert_eq!(series[1].requests, 4);
        assert_eq!(series[1].p95_ms, 20.0);
    }
}
