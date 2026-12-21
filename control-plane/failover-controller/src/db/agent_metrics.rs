use std::collections::HashMap;

use anyhow::Result;
use chrono::Utc;
use entity::entities::agent_metrics::{Column, Entity};
use sea_orm::sea_query::{Expr, Func};
use sea_orm::{ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, QuerySelect};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SustainedFloor {
    pub cpu: f32,
    pub memory: f32,
    pub disk: f32,
}

fn lowest(column: Column) -> sea_orm::sea_query::SimpleExpr {
    Func::min(Func::coalesce([
        Expr::col(column).into(),
        Expr::value(0.0f32),
    ]))
    .into()
}

pub async fn sustained_floors(
    db: &DatabaseConnection,
    window_secs: i64,
) -> Result<HashMap<Uuid, SustainedFloor>> {
    let cutoff = Utc::now().naive_utc() - chrono::Duration::seconds(window_secs);

    let rows = Entity::find()
        .select_only()
        .column(Column::AgentId)
        .column_as(lowest(Column::CpuUsagePercent), "cpu")
        .column_as(lowest(Column::MemoryUsagePercent), "memory")
        .column_as(lowest(Column::DiskUsagePercent), "disk")
        .filter(Column::Timestamp.gt(cutoff))
        .group_by(Column::AgentId)
        .into_tuple::<(Uuid, f32, f32, f32)>()
        .all(db)
        .await?;

    Ok(rows
        .into_iter()
        .map(|(id, cpu, memory, disk)| (id, SustainedFloor { cpu, memory, disk }))
        .collect())
}
