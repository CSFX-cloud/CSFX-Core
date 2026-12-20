use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

const UP: &str =
    "ALTER TABLE ingress_routes ADD COLUMN IF NOT EXISTS auth_required BOOLEAN NOT NULL DEFAULT FALSE";

const DOWN: &str = "ALTER TABLE ingress_routes DROP COLUMN IF EXISTS auth_required";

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
