use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

const UP: &str = r#"
ALTER TABLE "user"
    ADD COLUMN IF NOT EXISTS two_factor_last_step BIGINT,
    ADD COLUMN IF NOT EXISTS failed_logins INTEGER NOT NULL DEFAULT 0,
    ADD COLUMN IF NOT EXISTS locked_until TIMESTAMPTZ;
CREATE TABLE IF NOT EXISTS user_recovery_codes (
    user_id UUID NOT NULL REFERENCES "user"(id) ON DELETE CASCADE,
    code_hash TEXT NOT NULL,
    PRIMARY KEY (user_id, code_hash)
)"#;

const DOWN: &str = r#"
DROP TABLE IF EXISTS user_recovery_codes;
ALTER TABLE "user"
    DROP COLUMN IF EXISTS two_factor_last_step,
    DROP COLUMN IF EXISTS failed_logins,
    DROP COLUMN IF EXISTS locked_until"#;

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
