use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

const UP: &str = "CREATE TABLE IF NOT EXISTS agent_attestation_keys (
     agent_id UUID PRIMARY KEY REFERENCES agents(id) ON DELETE CASCADE,
     public_key BYTEA NOT NULL,
     pcr_selection BYTEA NOT NULL,
     pcr_digest BYTEA NOT NULL,
     enrolled_at TIMESTAMP NOT NULL DEFAULT (NOW() AT TIME ZONE 'utc')
 )";

const DOWN: &str = "DROP TABLE IF EXISTS agent_attestation_keys";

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
