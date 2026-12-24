use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

const UP: &str = "ALTER TABLE failover_events ADD COLUMN IF NOT EXISTS managed_service_id UUID
     REFERENCES managed_services(id) ON DELETE CASCADE;
 CREATE INDEX IF NOT EXISTS idx_failover_events_managed_service
     ON failover_events (managed_service_id) WHERE managed_service_id IS NOT NULL";

const DOWN: &str = "ALTER TABLE failover_events DROP COLUMN IF EXISTS managed_service_id";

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
