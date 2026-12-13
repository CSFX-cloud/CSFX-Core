use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

const UP: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS workload_events (
         id BIGSERIAL PRIMARY KEY,
         workload_id UUID NOT NULL REFERENCES workloads(id) ON DELETE CASCADE,
         status TEXT NOT NULL,
         reason TEXT,
         created_at TIMESTAMP NOT NULL DEFAULT (NOW() AT TIME ZONE 'utc')
     )",
    "CREATE INDEX IF NOT EXISTS idx_workload_events_workload ON workload_events (workload_id, id)",
    "CREATE OR REPLACE FUNCTION drop_stale_status_reason() RETURNS trigger LANGUAGE plpgsql AS $$
     BEGIN
         IF NEW.status IS DISTINCT FROM OLD.status
            AND NEW.status_reason IS NOT DISTINCT FROM OLD.status_reason THEN
             NEW.status_reason := NULL;
         END IF;
         RETURN NEW;
     END $$",
    "CREATE OR REPLACE FUNCTION record_workload_event() RETURNS trigger
     LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
     BEGIN
         IF TG_OP = 'UPDATE'
            AND NEW.status IS NOT DISTINCT FROM OLD.status
            AND NEW.status_reason IS NOT DISTINCT FROM OLD.status_reason THEN
             RETURN NULL;
         END IF;
         INSERT INTO workload_events (workload_id, status, reason)
         VALUES (NEW.id, NEW.status, NEW.status_reason);
         DELETE FROM workload_events WHERE workload_id = NEW.id AND id <= (
             SELECT id FROM workload_events WHERE workload_id = NEW.id
             ORDER BY id DESC OFFSET 50 LIMIT 1
         );
         RETURN NULL;
     END $$",
    "DROP TRIGGER IF EXISTS workloads_drop_stale_reason ON workloads",
    "CREATE TRIGGER workloads_drop_stale_reason BEFORE UPDATE ON workloads
     FOR EACH ROW EXECUTE FUNCTION drop_stale_status_reason()",
    "DROP TRIGGER IF EXISTS workloads_record_event ON workloads",
    "CREATE TRIGGER workloads_record_event AFTER INSERT OR UPDATE ON workloads
     FOR EACH ROW EXECUTE FUNCTION record_workload_event()",
];

const DOWN: &[&str] = &[
    "DROP TRIGGER IF EXISTS workloads_record_event ON workloads",
    "DROP TRIGGER IF EXISTS workloads_drop_stale_reason ON workloads",
    "DROP FUNCTION IF EXISTS record_workload_event()",
    "DROP FUNCTION IF EXISTS drop_stale_status_reason()",
    "DROP TABLE IF EXISTS workload_events",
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
