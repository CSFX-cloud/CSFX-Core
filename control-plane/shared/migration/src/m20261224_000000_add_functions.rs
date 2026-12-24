use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

const UP: &str = r#"
CREATE TABLE IF NOT EXISTS functions (
    id UUID PRIMARY KEY,
    resource_group_id UUID NOT NULL REFERENCES resource_groups(id) ON DELETE CASCADE,
    name VARCHAR(63) NOT NULL,
    runtime VARCHAR(16) NOT NULL,
    handler VARCHAR(255),
    memory_mib INTEGER NOT NULL,
    timeout_seconds INTEGER NOT NULL,
    min_instances INTEGER NOT NULL,
    max_instances INTEGER NOT NULL,
    env_vars JSONB NOT NULL,
    current_version_id UUID,
    revision_id UUID NOT NULL,
    created_at TIMESTAMP NOT NULL,
    updated_at TIMESTAMP NOT NULL,
    UNIQUE (resource_group_id, name)
);
CREATE TABLE IF NOT EXISTS function_versions (
    id UUID PRIMARY KEY,
    function_id UUID NOT NULL REFERENCES functions(id) ON DELETE CASCADE,
    number INTEGER NOT NULL,
    image TEXT NOT NULL,
    code BYTEA,
    size_bytes BIGINT NOT NULL,
    created_at TIMESTAMP NOT NULL,
    UNIQUE (function_id, number)
);
CREATE INDEX IF NOT EXISTS idx_functions_min_instances ON functions (id) WHERE min_instances > 0;
ALTER TABLE ingress_routes ALTER COLUMN workload_id DROP NOT NULL;
ALTER TABLE ingress_routes
    ADD COLUMN IF NOT EXISTS function_id UUID REFERENCES functions(id) ON DELETE CASCADE;
ALTER TABLE ingress_routes
    ADD CONSTRAINT ingress_routes_single_target CHECK (num_nonnulls(workload_id, function_id) = 1);
CREATE INDEX IF NOT EXISTS idx_ingress_routes_function_id ON ingress_routes (function_id);
"#;

const DOWN: &str = r#"
DELETE FROM ingress_routes WHERE function_id IS NOT NULL;
ALTER TABLE ingress_routes DROP CONSTRAINT IF EXISTS ingress_routes_single_target;
ALTER TABLE ingress_routes DROP COLUMN IF EXISTS function_id;
ALTER TABLE ingress_routes ALTER COLUMN workload_id SET NOT NULL;
DROP TABLE IF EXISTS function_versions;
DROP TABLE IF EXISTS functions;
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
