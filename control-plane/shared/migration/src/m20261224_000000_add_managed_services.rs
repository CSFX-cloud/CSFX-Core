use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

const UP: &str = "CREATE TABLE IF NOT EXISTS managed_services (
     id UUID PRIMARY KEY,
     resource_group_id UUID NOT NULL REFERENCES resource_groups(id) ON DELETE CASCADE,
     kind VARCHAR(32) NOT NULL,
     name VARCHAR(63) NOT NULL,
     spec JSONB NOT NULL,
     status VARCHAR(16) NOT NULL,
     status_reason TEXT,
     version INTEGER NOT NULL DEFAULT 1,
     observed JSONB,
     credential_hash TEXT,
     attempts INTEGER NOT NULL DEFAULT 0,
     next_reconcile_at TIMESTAMP,
     locked_until TIMESTAMP,
     lock_owner UUID,
     created_at TIMESTAMP NOT NULL,
     updated_at TIMESTAMP,
     UNIQUE (resource_group_id, kind, name)
 );
 CREATE INDEX IF NOT EXISTS idx_managed_services_due ON managed_services (next_reconcile_at);
 ALTER TABLE workloads ADD COLUMN IF NOT EXISTS managed_service_id UUID;
 ALTER TABLE volumes ADD COLUMN IF NOT EXISTS managed_service_id UUID;
 ALTER TABLE buckets ADD COLUMN IF NOT EXISTS managed_service_id UUID;
 CREATE UNIQUE INDEX IF NOT EXISTS uq_workloads_managed_service_name
     ON workloads (managed_service_id, name)
     WHERE managed_service_id IS NOT NULL AND replaces_workload_id IS NULL;
 CREATE UNIQUE INDEX IF NOT EXISTS uq_volumes_managed_service_name
     ON volumes (managed_service_id, name) WHERE managed_service_id IS NOT NULL;
 CREATE UNIQUE INDEX IF NOT EXISTS uq_buckets_managed_service_name
     ON buckets (managed_service_id, name) WHERE managed_service_id IS NOT NULL;
 CREATE TABLE IF NOT EXISTS resource_group_quotas (
     resource_group_id UUID PRIMARY KEY REFERENCES resource_groups(id) ON DELETE CASCADE,
     cpu_millicores BIGINT,
     memory_bytes BIGINT,
     storage_bytes BIGINT
 )";

const DOWN: &str = "DROP TABLE IF EXISTS resource_group_quotas;
 ALTER TABLE buckets DROP COLUMN IF EXISTS managed_service_id;
 ALTER TABLE volumes DROP COLUMN IF EXISTS managed_service_id;
 ALTER TABLE workloads DROP COLUMN IF EXISTS managed_service_id;
 DROP TABLE IF EXISTS managed_services";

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
