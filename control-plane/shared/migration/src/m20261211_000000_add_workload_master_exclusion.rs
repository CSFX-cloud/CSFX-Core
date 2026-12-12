use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

const UP: &[&str] = &[
    "ALTER TABLE workloads ADD COLUMN IF NOT EXISTS exclude_masters BOOLEAN NOT NULL DEFAULT FALSE",
    "INSERT INTO system_settings (key, value, updated_at)
     SELECT 'scheduling.masters_schedulable', 'true'::jsonb, NOW()
     WHERE EXISTS (SELECT 1 FROM agents WHERE role = 'master')
       AND NOT EXISTS (SELECT 1 FROM agents WHERE role = 'worker')
     ON CONFLICT (key) DO NOTHING",
];

const DOWN: &[&str] = &[
    "ALTER TABLE workloads DROP COLUMN IF EXISTS exclude_masters",
    "DELETE FROM system_settings WHERE key = 'scheduling.masters_schedulable'",
];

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
