use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

const UP: &str = r#"
ALTER TABLE functions ADD COLUMN IF NOT EXISTS secret_versions JSONB;
CREATE TABLE IF NOT EXISTS function_invocations (
    id UUID PRIMARY KEY,
    function_id UUID NOT NULL REFERENCES functions(id) ON DELETE CASCADE,
    version_id UUID,
    job_id UUID,
    source VARCHAR(16) NOT NULL,
    method VARCHAR(16) NOT NULL,
    path VARCHAR(512) NOT NULL,
    status_code INTEGER NOT NULL,
    error TEXT,
    cold_start BOOLEAN NOT NULL,
    duration_ms BIGINT NOT NULL,
    memory_mib INTEGER NOT NULL,
    log TEXT NOT NULL,
    created_at TIMESTAMP NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_function_invocations_function
    ON function_invocations (function_id, created_at DESC, id DESC);
CREATE INDEX IF NOT EXISTS idx_function_invocations_created_at
    ON function_invocations (created_at);
CREATE TABLE IF NOT EXISTS function_schedules (
    id UUID PRIMARY KEY,
    function_id UUID NOT NULL REFERENCES functions(id) ON DELETE CASCADE,
    expression VARCHAR(128) NOT NULL,
    request JSONB NOT NULL,
    enabled BOOLEAN NOT NULL,
    next_run_at TIMESTAMP NOT NULL,
    last_run_at TIMESTAMP,
    created_at TIMESTAMP NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_function_schedules_function ON function_schedules (function_id);
CREATE INDEX IF NOT EXISTS idx_function_schedules_due
    ON function_schedules (next_run_at) WHERE enabled;
CREATE TABLE IF NOT EXISTS function_jobs (
    id UUID PRIMARY KEY,
    function_id UUID NOT NULL REFERENCES functions(id) ON DELETE CASCADE,
    source VARCHAR(16) NOT NULL,
    request JSONB NOT NULL,
    status VARCHAR(16) NOT NULL,
    attempts INTEGER NOT NULL,
    due_at TIMESTAMP NOT NULL,
    last_error TEXT,
    created_at TIMESTAMP NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_function_jobs_function ON function_jobs (function_id, status);
CREATE INDEX IF NOT EXISTS idx_function_jobs_due ON function_jobs (due_at) WHERE status <> 'dead';
CREATE TABLE IF NOT EXISTS function_quotas (
    resource_group_id UUID PRIMARY KEY REFERENCES resource_groups(id) ON DELETE CASCADE,
    max_functions INTEGER NOT NULL,
    max_memory_mib BIGINT NOT NULL
);
"#;

const DOWN: &str = r#"
DROP TABLE IF EXISTS function_quotas;
DROP TABLE IF EXISTS function_jobs;
DROP TABLE IF EXISTS function_schedules;
DROP TABLE IF EXISTS function_invocations;
ALTER TABLE functions DROP COLUMN IF EXISTS secret_versions;
"#;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.get_connection().execute_unprepared(UP).await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.get_connection().execute_unprepared(DOWN).await?;
        Ok(())
    }
}
