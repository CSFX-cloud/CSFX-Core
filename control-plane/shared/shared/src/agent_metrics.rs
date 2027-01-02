use std::collections::HashMap;

use entity::entities::agent_metrics::{Entity, Model};
use sea_orm::{ConnectionTrait, DatabaseBackend, DbErr, EntityTrait, Statement};
use uuid::Uuid;

const LATEST_BY_AGENT_SQL: &str = "
SELECT latest.*
FROM agents
CROSS JOIN LATERAL (
    SELECT *
    FROM agent_metrics
    WHERE agent_metrics.agent_id = agents.id
    ORDER BY agent_metrics.timestamp DESC
    LIMIT 1
) latest";

pub async fn latest_by_agent(db: &impl ConnectionTrait) -> Result<HashMap<Uuid, Model>, DbErr> {
    let rows = Entity::find()
        .from_raw_sql(Statement::from_string(
            DatabaseBackend::Postgres,
            LATEST_BY_AGENT_SQL,
        ))
        .all(db)
        .await?;
    Ok(rows.into_iter().map(|row| (row.agent_id, row)).collect())
}
