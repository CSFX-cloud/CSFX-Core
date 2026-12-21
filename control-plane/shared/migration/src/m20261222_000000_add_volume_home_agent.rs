use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

const UP: &str = "ALTER TABLE volumes \
    ADD COLUMN IF NOT EXISTS node_local BOOLEAN NOT NULL DEFAULT FALSE, \
    ADD COLUMN IF NOT EXISTS home_agent_id UUID";

const DOWN: &str =
    "ALTER TABLE volumes DROP COLUMN IF EXISTS home_agent_id, DROP COLUMN IF EXISTS node_local";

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
