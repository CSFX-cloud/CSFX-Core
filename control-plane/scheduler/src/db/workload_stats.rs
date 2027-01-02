use chrono::Utc;
use sea_orm::{ConnectionTrait, DatabaseConnection, DbBackend, DbErr, Statement};
use uuid::Uuid;

use crate::models::workload::WorkloadStatsUpdate;

const UPDATE_STATS: &str = "
WITH reported AS (
    SELECT * FROM jsonb_to_recordset($1::jsonb) AS r(
        workload_id uuid,
        cpu_usage_percent float8,
        memory_usage_bytes bigint,
        network_rx_bytes bigint,
        network_tx_bytes bigint,
        volume_usage jsonb
    )
), unlocked AS (
    SELECT id FROM workloads
    WHERE assigned_agent_id = $2 AND id IN (SELECT workload_id FROM reported)
    FOR NO KEY UPDATE SKIP LOCKED
)
UPDATE workloads AS w SET
    cpu_usage_peak_percent = GREATEST(w.cpu_usage_peak_percent, r.cpu_usage_percent),
    memory_usage_peak_bytes = GREATEST(w.memory_usage_peak_bytes, r.memory_usage_bytes),
    cpu_usage_percent = r.cpu_usage_percent,
    memory_usage_bytes = r.memory_usage_bytes,
    network_rx_bytes = r.network_rx_bytes,
    network_tx_bytes = r.network_tx_bytes,
    volume_usage = r.volume_usage,
    stats_updated_at = $3::timestamp
FROM reported AS r JOIN unlocked AS u ON u.id = r.workload_id
WHERE w.id = u.id";

pub async fn update_stats(
    db: &DatabaseConnection,
    agent_id: Uuid,
    stats: &[WorkloadStatsUpdate],
) -> Result<(), DbErr> {
    let reported = serde_json::to_value(stats).map_err(|e| DbErr::Custom(e.to_string()))?;
    db.execute(Statement::from_sql_and_values(
        DbBackend::Postgres,
        UPDATE_STATS,
        [
            reported.into(),
            agent_id.into(),
            Utc::now().naive_utc().into(),
        ],
    ))
    .await?;
    Ok(())
}
