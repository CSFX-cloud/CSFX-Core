use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

const UP: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS trace_spans (
         trace_id TEXT NOT NULL,
         span_id TEXT NOT NULL,
         parent_span_id TEXT,
         resource_group_id UUID NOT NULL REFERENCES resource_groups(id) ON DELETE CASCADE,
         workload_id UUID NOT NULL,
         service TEXT NOT NULL,
         name TEXT NOT NULL,
         kind TEXT NOT NULL,
         start_time TIMESTAMP NOT NULL,
         duration_us BIGINT NOT NULL,
         http_method TEXT,
         http_route TEXT,
         status_code INTEGER,
         error BOOLEAN NOT NULL,
         attributes JSONB NOT NULL DEFAULT '{}'::jsonb,
         PRIMARY KEY (resource_group_id, trace_id, span_id)
     )",
    "CREATE INDEX IF NOT EXISTS idx_trace_spans_group_time ON trace_spans (resource_group_id, start_time DESC)",
    "CREATE INDEX IF NOT EXISTS idx_trace_spans_endpoints ON trace_spans (resource_group_id, start_time)
     WHERE kind = 'server' AND http_route IS NOT NULL",
    "CREATE INDEX IF NOT EXISTS idx_trace_spans_start ON trace_spans (start_time)",
    "CREATE INDEX IF NOT EXISTS idx_trace_spans_trace ON trace_spans (trace_id)",
];

const DOWN: &[&str] = &["DROP TABLE IF EXISTS trace_spans"];

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for statement in UP {
            manager
                .get_connection()
                .execute_unprepared(statement)
                .await?;
        }
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for statement in DOWN {
            manager
                .get_connection()
                .execute_unprepared(statement)
                .await?;
        }
        Ok(())
    }
}
