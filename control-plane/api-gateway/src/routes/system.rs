use std::{sync::LazyLock, time::Duration};

use axum::{
    body::Bytes,
    extract::{Query, State},
    http::{header, StatusCode},
    response::{IntoResponse, Json},
    routing::get,
    Router,
};
use entity::entities::{agent_metrics, agents};
use sea_orm::{
    ConnectionTrait, DatabaseBackend, DbConn, DbErr, EntityTrait, QueryResult, Statement,
};
use serde::{Deserialize, Serialize};
use shared::agent_metrics::latest_by_agent;
use tokio::sync::Mutex;
use uuid::Uuid;

use crate::auth::rbac::AuthenticatedUser;
use crate::system_collector::{LocalSystemCollector, LocalSystemMetrics};
use crate::ttl_cache::TtlCache;
use crate::AppState;

const CLUSTER_STATS_TTL: Duration = Duration::from_secs(5);
const CLUSTER_STATS_KEY: &str = "stats";

static CLUSTER_STATS: LazyLock<TtlCache<Bytes>> =
    LazyLock::new(|| TtlCache::new(CLUSTER_STATS_TTL));
static CLUSTER_STATS_READER: Mutex<()> = Mutex::const_new(());

#[derive(Debug, Serialize, Deserialize)]
pub struct SystemInfoResponse {
    pub hostname: String,
    pub os_name: String,
    pub os_version: String,
    pub kernel_version: String,
    pub uptime_seconds: u64,
    pub cpu_model: String,
    pub cpu_cores: u32,
    pub cpu_threads: u32,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SystemMetricsResponse {
    pub metrics: LocalSystemMetrics,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct NodeStats {
    pub agent_id: String,
    pub name: String,
    pub hostname: String,
    pub status: String,
    pub cpu_usage_percent: Option<f32>,
    pub memory_total_bytes: Option<i64>,
    pub memory_used_bytes: Option<i64>,
    pub disk_total_bytes: Option<i64>,
    pub disk_used_bytes: Option<i64>,
    pub uptime_seconds: Option<i64>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ClusterStats {
    pub node_count: usize,
    pub online_count: usize,
    pub total_cpu_cores: i64,
    pub avg_cpu_usage_percent: f32,
    pub total_memory_bytes: i64,
    pub used_memory_bytes: i64,
    pub total_disk_bytes: i64,
    pub used_disk_bytes: i64,
    pub nodes: Vec<NodeStats>,
}

fn is_container_id(hostname: &str) -> bool {
    if std::env::var("CSFX_INCLUDE_CONTAINERS").as_deref() == Ok("true") {
        return false;
    }
    let trimmed = hostname.trim();
    trimmed.len() == 12 && trimmed.chars().all(|c| c.is_ascii_hexdigit())
}

#[derive(Debug, Serialize, Deserialize)]
pub struct HealthHistoryPoint {
    pub bucket: String,
    pub online_count: i64,
}

#[derive(Debug, Serialize)]
pub struct UsageHistoryPoint {
    pub bucket: String,
    pub cpu: f64,
    pub memory: f64,
    pub disk: f64,
    pub rx_bps: f64,
    pub tx_bps: f64,
}

#[derive(Debug, Deserialize)]
pub struct HistoryRangeQuery {
    pub range: Option<String>,
    pub agent_id: Option<Uuid>,
}

pub fn readiness_routes() -> Router<AppState> {
    Router::new()
        .route("/ready", get(readiness))
        .route("/public-key", get(readiness))
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/system/health", get(health_check))
        .route("/system/info", get(get_system_info))
        .route("/system/metrics", get(get_system_metrics))
        .route("/system/stats", get(get_cluster_stats))
        .route("/system/stats/history", get(get_health_history))
        .route("/system/stats/usage", get(get_usage_history))
}

async fn collect_local_metrics() -> LocalSystemMetrics {
    let collector = LocalSystemCollector::shared();
    tokio::task::spawn_blocking(move || collector.collect())
        .await
        .expect("metrics collection task panicked")
}

async fn health_check() -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "status": "healthy",
        "service": "csfx-core-backend"
    }))
}

async fn readiness(State(state): State<AppState>) -> StatusCode {
    let probe = Statement::from_string(DatabaseBackend::Postgres, "SELECT 1");
    match state.db_conn.execute(probe).await {
        Ok(_) => StatusCode::NO_CONTENT,
        Err(error) => {
            tracing::warn!(error = %error, "readiness probe failed");
            StatusCode::SERVICE_UNAVAILABLE
        }
    }
}

async fn get_system_info(
    _auth: AuthenticatedUser,
    State(_state): State<AppState>,
) -> Json<SystemInfoResponse> {
    let metrics = collect_local_metrics().await;

    Json(SystemInfoResponse {
        hostname: metrics.hostname,
        os_name: metrics.os_name,
        os_version: metrics.os_version,
        kernel_version: metrics.kernel_version,
        uptime_seconds: metrics.uptime_seconds,
        cpu_model: metrics.cpu_model,
        cpu_cores: metrics.cpu_cores,
        cpu_threads: metrics.cpu_threads,
    })
}

async fn get_system_metrics(
    _auth: AuthenticatedUser,
    State(_state): State<AppState>,
) -> Json<SystemMetricsResponse> {
    let metrics = collect_local_metrics().await;
    Json(SystemMetricsResponse { metrics })
}

fn node_stats((agent, metric): (agents::Model, Option<agent_metrics::Model>)) -> NodeStats {
    let metric = metric.as_ref();
    NodeStats {
        agent_id: agent.id.to_string(),
        name: agent.name,
        hostname: agent.hostname,
        status: agent.status,
        cpu_usage_percent: metric.and_then(|m| m.cpu_usage_percent),
        memory_total_bytes: metric.and_then(|m| m.memory_total_bytes),
        memory_used_bytes: metric.and_then(|m| m.memory_used_bytes),
        disk_total_bytes: metric.and_then(|m| m.disk_total_bytes),
        disk_used_bytes: metric.and_then(|m| m.disk_used_bytes),
        uptime_seconds: metric.and_then(|m| m.uptime_seconds),
    }
}

fn cluster_stats(hosts: Vec<(agents::Model, Option<agent_metrics::Model>)>) -> ClusterStats {
    let total_cpu_cores = hosts
        .iter()
        .filter_map(|(_, metric)| metric.as_ref()?.cpu_cores)
        .map(i64::from)
        .sum();
    let nodes: Vec<NodeStats> = hosts.into_iter().map(node_stats).collect();
    let cpu_usage: Vec<f32> = nodes.iter().filter_map(|n| n.cpu_usage_percent).collect();
    let total = |bytes: fn(&NodeStats) -> Option<i64>| nodes.iter().filter_map(bytes).sum();

    ClusterStats {
        node_count: nodes.len(),
        online_count: nodes
            .iter()
            .filter(|n| n.status.eq_ignore_ascii_case("online"))
            .count(),
        total_cpu_cores,
        avg_cpu_usage_percent: cpu_usage.iter().sum::<f32>() / cpu_usage.len().max(1) as f32,
        total_memory_bytes: total(|n| n.memory_total_bytes),
        used_memory_bytes: total(|n| n.memory_used_bytes),
        total_disk_bytes: total(|n| n.disk_total_bytes),
        used_disk_bytes: total(|n| n.disk_used_bytes),
        nodes,
    }
}

async fn read_cluster_stats(db: &DbConn) -> Result<ClusterStats, DbErr> {
    let all_agents = agents::Entity::find().all(db).await?;
    let mut latest_metrics = latest_by_agent(db).await?;
    let hosts = all_agents
        .into_iter()
        .filter(|agent| !is_container_id(&agent.hostname))
        .map(|agent| {
            let metric = latest_metrics.remove(&agent.id);
            (agent, metric)
        })
        .collect();
    Ok(cluster_stats(hosts))
}

async fn load_cluster_stats(db: &DbConn) -> anyhow::Result<Bytes> {
    let _single_reader = CLUSTER_STATS_READER.lock().await;
    if let Some(body) = CLUSTER_STATS.get(CLUSTER_STATS_KEY) {
        return Ok(body);
    }
    let body = Bytes::from(serde_json::to_vec(&read_cluster_stats(db).await?)?);
    CLUSTER_STATS.insert(CLUSTER_STATS_KEY, body.clone());
    Ok(body)
}

async fn get_cluster_stats(
    _auth: AuthenticatedUser,
    State(state): State<AppState>,
) -> Result<impl IntoResponse, StatusCode> {
    let body = load_cluster_stats(&state.db_conn).await.map_err(|e| {
        tracing::error!(error = %e, "failed to load cluster stats");
        StatusCode::INTERNAL_SERVER_ERROR
    })?;
    Ok(([(header::CONTENT_TYPE, "application/json")], body))
}

async fn get_health_history(
    _auth: AuthenticatedUser,
    Query(params): Query<HistoryRangeQuery>,
    State(state): State<AppState>,
) -> Result<Json<Vec<HealthHistoryPoint>>, StatusCode> {
    let range = params.range.as_deref().unwrap_or("1h");

    let (interval_str, bucket_seconds, limit_n) = match range {
        "24h" => ("24 hours", 3600i64, 24usize),
        "7d" => ("7 days", 3600i64, 168usize),
        "30d" => ("30 days", 21600i64, 120usize),
        _ => ("1 hour", 300i64, 12usize),
    };

    let sql = format!(
        r#"
        SELECT
            to_timestamp(floor(extract(epoch from timestamp) / {bucket_seconds}) * {bucket_seconds}) AS bucket,
            COUNT(DISTINCT agent_id) AS online_count
        FROM agent_metrics
        WHERE timestamp >= NOW() - INTERVAL '{interval}'
        GROUP BY bucket
        ORDER BY bucket ASC
        LIMIT {limit}
        "#,
        bucket_seconds = bucket_seconds,
        interval = interval_str,
        limit = limit_n,
    );

    let rows = state
        .db_conn
        .query_all(Statement::from_string(DatabaseBackend::Postgres, sql))
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "failed to query health history");
            StatusCode::INTERNAL_SERVER_ERROR
        })?;

    let points = rows
        .into_iter()
        .map(|row| {
            let bucket = bucket_timestamp(&row);
            let online_count: i64 = row.try_get("", "online_count").unwrap_or(0);
            HealthHistoryPoint {
                bucket,
                online_count,
            }
        })
        .collect();

    Ok(Json(points))
}

fn bucket_timestamp(row: &QueryResult) -> String {
    let bucket: chrono::DateTime<chrono::Utc> = row.try_get("", "bucket").unwrap_or_default();
    bucket.format("%Y-%m-%dT%H:%M:%S").to_string()
}

fn usage_range(range: Option<&str>) -> (&'static str, i64) {
    match range {
        Some("7d") => ("7 days", 3600),
        Some("24h") => ("24 hours", 900),
        _ => ("1 hour", 60),
    }
}

fn usage_history_sql(interval: &str, bucket_seconds: i64, agent_id: Option<Uuid>) -> String {
    let agent_filter = agent_id
        .map(|id| format!("AND agent_id = '{id}'"))
        .unwrap_or_default();
    format!(
        r#"
        WITH per_agent AS (
            SELECT
                agent_id,
                to_timestamp(floor(extract(epoch from timestamp) / {bucket_seconds}) * {bucket_seconds}) AS bucket,
                AVG(cpu_usage_percent) AS cpu,
                AVG(memory_usage_percent) AS memory,
                AVG(disk_usage_percent) AS disk,
                MAX(network_rx_bytes) AS rx_total,
                MAX(network_tx_bytes) AS tx_total
            FROM agent_metrics
            WHERE timestamp >= NOW() - INTERVAL '{interval}' {agent_filter}
            GROUP BY agent_id, bucket
        ),
        rated AS (
            SELECT
                bucket, cpu, memory, disk,
                (GREATEST(rx_total - LAG(rx_total) OVER w, 0) / {bucket_seconds}.0)::double precision AS rx_bps,
                (GREATEST(tx_total - LAG(tx_total) OVER w, 0) / {bucket_seconds}.0)::double precision AS tx_bps
            FROM per_agent
            WINDOW w AS (PARTITION BY agent_id ORDER BY bucket)
        )
        SELECT
            bucket,
            AVG(cpu) AS cpu,
            AVG(memory) AS memory,
            AVG(disk) AS disk,
            COALESCE(SUM(rx_bps), 0) AS rx_bps,
            COALESCE(SUM(tx_bps), 0) AS tx_bps
        FROM rated
        GROUP BY bucket
        ORDER BY bucket ASC
        "#
    )
}

fn usage_point(row: QueryResult) -> UsageHistoryPoint {
    let bucket = bucket_timestamp(&row);
    let number = |column: &str| {
        row.try_get::<Option<f64>>("", column)
            .ok()
            .flatten()
            .unwrap_or(0.0)
    };
    UsageHistoryPoint {
        bucket,
        cpu: number("cpu"),
        memory: number("memory"),
        disk: number("disk"),
        rx_bps: number("rx_bps"),
        tx_bps: number("tx_bps"),
    }
}

async fn get_usage_history(
    _auth: AuthenticatedUser,
    Query(params): Query<HistoryRangeQuery>,
    State(state): State<AppState>,
) -> Result<Json<Vec<UsageHistoryPoint>>, StatusCode> {
    let (interval, bucket_seconds) = usage_range(params.range.as_deref());
    let sql = usage_history_sql(interval, bucket_seconds, params.agent_id);
    let rows = state
        .db_conn
        .query_all(Statement::from_string(DatabaseBackend::Postgres, sql))
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "failed to query usage history");
            StatusCode::INTERNAL_SERVER_ERROR
        })?;

    Ok(Json(rows.into_iter().map(usage_point).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usage_ranges_map_to_interval_and_bucket_size() {
        assert_eq!(usage_range(Some("7d")), ("7 days", 3600));
        assert_eq!(usage_range(Some("24h")), ("24 hours", 900));
        assert_eq!(usage_range(Some("1h")), ("1 hour", 60));
        assert_eq!(usage_range(Some("bogus")), ("1 hour", 60));
        assert_eq!(usage_range(None), ("1 hour", 60));
    }

    #[test]
    fn usage_sql_embeds_interval_bucket_and_agent_filter() {
        let agent = Uuid::new_v4();
        let filtered = usage_history_sql("7 days", 3600, Some(agent));
        assert!(filtered.contains("INTERVAL '7 days'"));
        assert!(filtered.contains("/ 3600) * 3600"));
        assert!(filtered.contains("LAG(rx_total)"));
        assert!(filtered.contains(&format!("AND agent_id = '{agent}'")));

        let unfiltered = usage_history_sql("1 hour", 60, None);
        assert!(!unfiltered.contains("AND agent_id"));
        assert!(unfiltered.contains("ORDER BY bucket ASC"));
    }

    #[test]
    fn container_ids_are_twelve_hex_characters() {
        std::env::remove_var("CSFX_INCLUDE_CONTAINERS");
        assert!(is_container_id("0123456789ab"));
        assert!(is_container_id("  0123456789AB \n"));
        assert!(!is_container_id("0123456789a"));
        assert!(!is_container_id("0123456789abc"));
        assert!(!is_container_id("node-alpha01"));
        assert!(!is_container_id("zzzzzzzzzzzz"));

        std::env::set_var("CSFX_INCLUDE_CONTAINERS", "true");
        assert!(!is_container_id("0123456789ab"));
        std::env::remove_var("CSFX_INCLUDE_CONTAINERS");
    }
}
