use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

const UP: &str = "
ALTER TABLE exports ADD COLUMN IF NOT EXISTS kind TEXT NOT NULL DEFAULT 'full';
ALTER TABLE exports ADD COLUMN IF NOT EXISTS target TEXT;
CREATE INDEX IF NOT EXISTS idx_exports_scope ON exports (scope_kind, scope_id, target, created_at DESC)";

const DOWN: &str = "
DROP INDEX IF EXISTS idx_exports_scope;
ALTER TABLE exports DROP COLUMN IF EXISTS target;
ALTER TABLE exports DROP COLUMN IF EXISTS kind";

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
