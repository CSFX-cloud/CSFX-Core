use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

const CREATE_PRUNE_AUDIT: &str = "
CREATE OR REPLACE FUNCTION prune_audit_log(cutoff TIMESTAMPTZ) RETURNS BIGINT
LANGUAGE sql SECURITY DEFINER SET search_path = public, pg_temp AS $$
    WITH removed AS (
        DELETE FROM audit_log WHERE ctid IN (
            SELECT ctid FROM audit_log
            WHERE last_seen_at < LEAST(cutoff, now() - INTERVAL '30 days') LIMIT 10000
        ) RETURNING 1
    )
    SELECT count(*) FROM removed
$$;
REVOKE ALL ON FUNCTION prune_audit_log(TIMESTAMPTZ) FROM PUBLIC";

const CREATE_ENSURE_PARTITIONS: &str = "
CREATE OR REPLACE FUNCTION ensure_vault_audit_partitions() RETURNS VOID
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp AS $$
DECLARE
    month DATE := date_trunc('month', now())::date;
BEGIN
    FOR step IN 0..3 LOOP
        EXECUTE format(
            'CREATE TABLE IF NOT EXISTS %I PARTITION OF vault_audit FOR VALUES FROM (%L) TO (%L)',
            'vault_audit_' || to_char(month, 'YYYY_MM'),
            month,
            (month + INTERVAL '1 month')::date
        );
        month := (month + INTERVAL '1 month')::date;
    END LOOP;
END
$$;
REVOKE ALL ON FUNCTION ensure_vault_audit_partitions() FROM PUBLIC";

const DOWN: &str = "
DROP FUNCTION IF EXISTS prune_audit_log(TIMESTAMPTZ);
DROP FUNCTION IF EXISTS ensure_vault_audit_partitions()";

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();
        db.execute_unprepared(CREATE_PRUNE_AUDIT).await?;
        db.execute_unprepared(CREATE_ENSURE_PARTITIONS).await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.get_connection().execute_unprepared(DOWN).await?;
        Ok(())
    }
}
