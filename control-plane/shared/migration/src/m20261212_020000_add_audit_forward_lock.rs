use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

const UP: &str = "
CREATE OR REPLACE FUNCTION public.csfx_mark_audit_insert() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    PERFORM pg_advisory_xact_lock_shared(hashtext('csfx.audit_forward'));
    RETURN NULL;
END
$$;
DROP TRIGGER IF EXISTS csfx_audit_forward_lock ON audit_log;
CREATE TRIGGER csfx_audit_forward_lock BEFORE INSERT ON audit_log
    FOR EACH STATEMENT EXECUTE FUNCTION public.csfx_mark_audit_insert();
DROP TRIGGER IF EXISTS csfx_audit_forward_lock ON vault_audit;
CREATE TRIGGER csfx_audit_forward_lock BEFORE INSERT ON vault_audit
    FOR EACH STATEMENT EXECUTE FUNCTION public.csfx_mark_audit_insert()";

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.get_connection().execute_unprepared(UP).await?;
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Ok(())
    }
}
