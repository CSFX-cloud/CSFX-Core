use chrono::Utc;
use entity::entities::workloads;
use sea_orm::{
    sea_query::Expr, ColumnTrait, ConnectionTrait, DatabaseConnection, DbBackend, DbErr,
    EntityTrait, QueryFilter, Statement,
};
use uuid::Uuid;

pub struct ReportedStatus<'a> {
    pub workload_id: Uuid,
    pub container_id: &'a str,
    pub status: &'a str,
    pub reason: &'a str,
}

pub async fn apply_reported_statuses(
    db: &DatabaseConnection,
    agent_id: Uuid,
    reported: &[ReportedStatus<'_>],
) -> Result<Vec<(Uuid, String)>, DbErr> {
    if reported.is_empty() {
        return Ok(Vec::new());
    }
    let mut values: Vec<sea_orm::Value> = vec![agent_id.into(), Utc::now().naive_utc().into()];
    let rows = reported
        .iter()
        .map(|entry| {
            values.push(entry.workload_id.into());
            values.push(entry.status.into());
            values.push(entry.container_id.into());
            values.push(entry.reason.into());
            let last = values.len();
            format!(
                "(${}::uuid, ${}::text, ${}::text, ${}::text)",
                last - 3,
                last - 2,
                last - 1,
                last
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!(
        "UPDATE workloads AS w SET status = v.status, observed_status = v.status, \
         status_reason = NULLIF(v.reason, ''), \
         container_id = COALESCE(NULLIF(v.container_id, ''), w.container_id), updated_at = $2::timestamp \
         FROM (VALUES {rows}) AS v(id, status, container_id, reason) \
         WHERE w.id = v.id AND w.assigned_agent_id = $1 AND w.desired_state <> 'stopped' AND (w.status IS DISTINCT FROM v.status \
         OR w.replaces_workload_id IS NOT NULL \
         OR w.observed_status IS DISTINCT FROM v.status \
         OR w.status_reason IS DISTINCT FROM NULLIF(v.reason, '') \
         OR (v.container_id <> '' AND w.container_id IS DISTINCT FROM v.container_id)) \
         RETURNING w.id, w.status"
    );
    db.query_all(Statement::from_sql_and_values(
        DbBackend::Postgres,
        sql,
        values,
    ))
    .await?
    .iter()
    .map(|row| Ok((row.try_get("", "id")?, row.try_get("", "status")?)))
    .collect()
}

pub async fn set_pending_reason(
    db: &DatabaseConnection,
    workload_id: Uuid,
    reason: &str,
) -> Result<(), DbErr> {
    workloads::Entity::update_many()
        .col_expr(workloads::Column::StatusReason, Expr::value(reason))
        .filter(workloads::Column::Id.eq(workload_id))
        .filter(workloads::Column::AssignedAgentId.is_null())
        .filter(
            workloads::Column::StatusReason
                .is_null()
                .or(workloads::Column::StatusReason.ne(reason)),
        )
        .exec(db)
        .await?;
    Ok(())
}
