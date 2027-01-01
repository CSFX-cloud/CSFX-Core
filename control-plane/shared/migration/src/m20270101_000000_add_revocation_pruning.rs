use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

const UP: &str = "
CREATE OR REPLACE FUNCTION prune_certificate_revocations(cutoff TIMESTAMP) RETURNS SETOF UUID
LANGUAGE sql SECURITY DEFINER SET search_path = public, pg_temp AS $$
    DELETE FROM certificate_revocations WHERE ctid IN (
        SELECT r.ctid FROM certificate_revocations r
        WHERE r.revoked_at < LEAST(cutoff, (now() AT TIME ZONE 'utc') - INTERVAL '30 days')
          AND NOT EXISTS (
            SELECT 1 FROM agent_certificates c
            WHERE c.serial_number = r.serial_number
              AND c.expires_at > now() AT TIME ZONE 'utc'
        ) LIMIT 10000
    ) RETURNING id
$$;
REVOKE ALL ON FUNCTION prune_certificate_revocations(TIMESTAMP) FROM PUBLIC";

const DOWN: &str = "DROP FUNCTION IF EXISTS prune_certificate_revocations(TIMESTAMP)";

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
