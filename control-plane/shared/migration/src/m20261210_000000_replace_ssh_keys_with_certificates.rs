use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

const UP: &str = r#"
DROP TABLE IF EXISTS user_ssh_keys;

CREATE TABLE IF NOT EXISTS ssh_certificate_requests (
    id UUID PRIMARY KEY,
    requester_id UUID NOT NULL REFERENCES "user" (id) ON DELETE CASCADE,
    agent_id UUID NOT NULL REFERENCES agents (id) ON DELETE CASCADE,
    public_key TEXT NOT NULL,
    approved_by UUID REFERENCES "user" (id) ON DELETE SET NULL,
    certificate TEXT,
    expires_at TIMESTAMP NOT NULL,
    created_at TIMESTAMP NOT NULL
);
"#;

const DOWN: &str = r#"
DROP TABLE IF EXISTS ssh_certificate_requests;

CREATE TABLE IF NOT EXISTS user_ssh_keys (
    id UUID PRIMARY KEY,
    user_id UUID NOT NULL,
    name VARCHAR NOT NULL,
    public_key TEXT NOT NULL,
    fingerprint VARCHAR NOT NULL,
    created_at TIMESTAMP NOT NULL,
    expires_at TIMESTAMP
);
"#;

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
