use chrono::{DateTime, NaiveDateTime, TimeZone, Utc};
use sea_orm::{DatabaseConnection, DbErr, FromQueryResult, JsonValue};
use serde::Serialize;
use std::collections::BTreeMap;

use super::filter::{
    attribute_text, like_pattern, prefix_pattern, scope_clause, services, window_clause, Params,
    Scope, SpanFilter,
};

const MAX_TRACE_SPANS: u32 = 5_000;
const MICROS_PER_MILLI: f64 = 1_000.0;

#[derive(Debug, Clone)]
pub struct TraceQuery {
    pub spans: SpanFilter,
    pub errors_only: bool,
    pub min_duration_ms: Option<f64>,
    pub limit: u64,
    pub offset: u64,
}

#[derive(Debug, Serialize)]
pub struct TraceSummary {
    pub trace_id: String,
    pub root_service: String,
    pub root_name: String,
    pub status_code: Option<i32>,
    pub duration_ms: f64,
    pub span_count: i64,
    pub error: bool,
    pub started_at: DateTime<Utc>,
}

#[derive(Debug, Serialize)]
pub struct TraceList {
    pub services: Vec<String>,
    pub traces: Vec<TraceSummary>,
    pub total: i64,
    pub error_count: i64,
    pub p95_ms: f64,
}

#[derive(Debug, Serialize)]
pub struct SpanView {
    pub span_id: String,
    pub parent_span_id: Option<String>,
    pub service: String,
    pub name: String,
    pub kind: String,
    pub offset_ms: f64,
    pub duration_ms: f64,
    pub error: bool,
    pub attributes: BTreeMap<String, String>,
}

#[derive(Debug, Serialize)]
pub struct TraceDetail {
    #[serde(flatten)]
    pub summary: TraceSummary,
    pub spans: Vec<SpanView>,
}

#[derive(FromQueryResult)]
struct TraceRow {
    trace_id: String,
    started: NaiveDateTime,
    duration_ms: f64,
    spans: i64,
    failed: bool,
    root_service: String,
    root_name: String,
    status_code: Option<i32>,
}

#[derive(FromQueryResult)]
struct Totals {
    total: i64,
    error_count: i64,
    p95_ms: f64,
}

#[derive(FromQueryResult)]
struct SpanRow {
    span_id: String,
    parent_span_id: Option<String>,
    service: String,
    name: String,
    kind: String,
    start_time: NaiveDateTime,
    duration_us: i64,
    error: bool,
    status_code: Option<i32>,
    attributes: JsonValue,
}

pub async fn list(db: &DatabaseConnection, query: &TraceQuery) -> Result<TraceList, DbErr> {
    let mut params = Params::default();
    let filtered = filtered_traces(&mut params, query);
    let sql = format!(
        "{filtered} SELECT f.trace_id, f.started, f.duration_ms, f.spans, f.failed,
             r.service AS root_service, r.name AS root_name, r.status_code
         FROM filtered f CROSS JOIN LATERAL (
             SELECT service, name, status_code FROM trace_spans s
             WHERE s.resource_group_id = f.resource_group_id AND s.trace_id = f.trace_id
             ORDER BY (s.parent_span_id IS NULL) DESC, s.start_time LIMIT 1
         ) r
         ORDER BY f.started DESC LIMIT {} OFFSET {}",
        params.bind(query.limit as i64),
        params.bind(query.offset as i64),
    );
    let rows = TraceRow::find_by_statement(params.statement(db, sql))
        .all(db)
        .await?;
    let totals = totals(db, query).await?;
    Ok(TraceList {
        services: services(db, &query.spans).await?,
        traces: rows.into_iter().map(summary).collect(),
        total: totals.total,
        error_count: totals.error_count,
        p95_ms: totals.p95_ms,
    })
}

async fn totals(db: &DatabaseConnection, query: &TraceQuery) -> Result<Totals, DbErr> {
    let mut params = Params::default();
    let filtered = filtered_traces(&mut params, query);
    let sql = format!(
        "{filtered} SELECT COUNT(*) AS total, COUNT(*) FILTER (WHERE failed) AS error_count,
             COALESCE(percentile_cont(0.95) WITHIN GROUP (ORDER BY duration_ms), 0) AS p95_ms
         FROM filtered"
    );
    let totals = Totals::find_by_statement(params.statement(db, sql))
        .one(db)
        .await?;
    Ok(totals.unwrap_or(Totals {
        total: 0,
        error_count: 0,
        p95_ms: 0.0,
    }))
}

fn filtered_traces(params: &mut Params, query: &TraceQuery) -> String {
    let window = window_clause(params, &query.spans);
    let mut matches = Vec::new();
    if let Some(service) = &query.spans.service {
        matches.push(format!(
            "BOOL_OR(service = {})",
            params.bind(service.clone())
        ));
    }
    if let Some(search) = &query.spans.search {
        let pattern = params.bind(like_pattern(search));
        let prefix = params.bind(prefix_pattern(&search.to_ascii_lowercase()));
        matches.push(format!("(BOOL_OR(name ILIKE {pattern} OR http_route ILIKE {pattern}) OR trace_id LIKE {prefix})"));
    }
    if query.errors_only {
        matches.push("BOOL_OR(error)".to_string());
    }
    let having = if matches.is_empty() {
        String::new()
    } else {
        format!("HAVING {}", matches.join(" AND "))
    };
    let minimum = query
        .min_duration_ms
        .map(|ms| format!("WHERE duration_ms >= {}", params.bind(ms)))
        .unwrap_or_default();
    format!(
        "WITH traces AS (
             SELECT resource_group_id, trace_id, MIN(start_time) AS started,
                 CAST(EXTRACT(EPOCH FROM MAX(start_time + duration_us * INTERVAL '1 microsecond') - MIN(start_time)) * 1000 AS float8) AS duration_ms,
                 COUNT(*) AS spans, BOOL_OR(error) AS failed
             FROM trace_spans WHERE {window}
             GROUP BY resource_group_id, trace_id {having}
         ), filtered AS (SELECT * FROM traces {minimum})"
    )
}

pub async fn detail(
    db: &DatabaseConnection,
    scope: &Scope,
    trace_id: &str,
) -> Result<Option<TraceDetail>, DbErr> {
    let mut params = Params::default();
    let clause = scope_clause(&mut params, scope);
    let sql = format!(
        "SELECT span_id, parent_span_id, service, name, kind, start_time, duration_us, error, status_code, attributes
         FROM trace_spans WHERE trace_id = {} AND {clause} ORDER BY start_time LIMIT {MAX_TRACE_SPANS}",
        params.bind(trace_id.to_ascii_lowercase()),
    );
    let rows = SpanRow::find_by_statement(params.statement(db, sql))
        .all(db)
        .await?;
    Ok(assemble(trace_id, rows))
}

fn assemble(trace_id: &str, rows: Vec<SpanRow>) -> Option<TraceDetail> {
    let started = rows.iter().map(|row| row.start_time).min()?;
    let ended = rows
        .iter()
        .map(|row| row.start_time + chrono::Duration::microseconds(row.duration_us))
        .max()?;
    let root = rows
        .iter()
        .find(|row| row.parent_span_id.is_none())
        .unwrap_or(&rows[0]);
    let summary = TraceSummary {
        trace_id: trace_id.to_ascii_lowercase(),
        root_service: root.service.clone(),
        root_name: root.name.clone(),
        status_code: root.status_code,
        duration_ms: millis(ended - started),
        span_count: rows.len() as i64,
        error: rows.iter().any(|row| row.error),
        started_at: Utc.from_utc_datetime(&started),
    };
    let spans = rows
        .into_iter()
        .map(|row| span_view(row, started))
        .collect();
    Some(TraceDetail { summary, spans })
}

fn span_view(row: SpanRow, started: NaiveDateTime) -> SpanView {
    let attributes = row
        .attributes
        .as_object()
        .map(|map| {
            map.iter()
                .map(|(key, value)| (key.clone(), attribute_text(value)))
                .collect()
        })
        .unwrap_or_default();
    SpanView {
        span_id: row.span_id,
        parent_span_id: row.parent_span_id,
        service: row.service,
        name: row.name,
        kind: row.kind,
        offset_ms: millis(row.start_time - started),
        duration_ms: row.duration_us as f64 / MICROS_PER_MILLI,
        error: row.error,
        attributes,
    }
}

fn summary(row: TraceRow) -> TraceSummary {
    TraceSummary {
        trace_id: row.trace_id,
        root_service: row.root_service,
        root_name: row.root_name,
        status_code: row.status_code,
        duration_ms: row.duration_ms,
        span_count: row.spans,
        error: row.failed,
        started_at: Utc.from_utc_datetime(&row.started),
    }
}

fn millis(duration: chrono::Duration) -> f64 {
    duration.num_microseconds().unwrap_or(i64::MAX) as f64 / MICROS_PER_MILLI
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(
        span: &str,
        parent: Option<&str>,
        offset_us: i64,
        duration_us: i64,
        error: bool,
    ) -> SpanRow {
        SpanRow {
            span_id: span.to_string(),
            parent_span_id: parent.map(str::to_string),
            service: "api".to_string(),
            name: format!("span {span}"),
            kind: "server".to_string(),
            start_time: DateTime::from_timestamp(1_766_000_000, 0)
                .unwrap()
                .naive_utc()
                + chrono::Duration::microseconds(offset_us),
            duration_us,
            error,
            status_code: parent.is_none().then_some(502),
            attributes: serde_json::json!({ "http.route": "/x", "retries": 2 }),
        }
    }

    #[test]
    fn traces_are_measured_from_the_first_span_to_the_last_end() {
        let detail = assemble(
            "ABC",
            vec![
                row("b", Some("a"), 5_000, 50_000, true),
                row("a", None, 0, 20_000, false),
            ],
        )
        .unwrap();
        assert_eq!(detail.summary.trace_id, "abc");
        assert_eq!(detail.summary.root_name, "span a");
        assert_eq!(detail.summary.status_code, Some(502));
        assert_eq!(detail.summary.duration_ms, 55.0);
        assert!(detail.summary.error);
        assert_eq!(detail.spans[0].offset_ms, 5.0);
        assert_eq!(detail.spans[0].attributes["retries"], "2");
    }

    #[test]
    fn unknown_traces_have_no_detail() {
        assert!(assemble("abc", vec![]).is_none());
    }

    #[test]
    fn trace_filters_only_add_the_clauses_they_need() {
        let query = TraceQuery {
            spans: SpanFilter::new(
                Scope::All,
                DateTime::from_timestamp(0, 0).unwrap().naive_utc(),
                None,
                None,
            ),
            errors_only: false,
            min_duration_ms: None,
            limit: 10,
            offset: 0,
        };
        let sql = filtered_traces(&mut Params::default(), &query);
        assert!(!sql.contains("HAVING"));
        assert!(sql.contains("SELECT * FROM traces )"));
    }
}
