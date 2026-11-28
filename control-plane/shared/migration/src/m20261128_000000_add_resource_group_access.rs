use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

const UP: &str = r#"
CREATE TABLE IF NOT EXISTS resource_group_members (
    id UUID PRIMARY KEY,
    resource_group_id UUID NOT NULL REFERENCES resource_groups (id) ON DELETE CASCADE,
    user_id UUID NOT NULL REFERENCES "user" (id) ON DELETE CASCADE,
    role_id UUID NOT NULL REFERENCES role (id) ON DELETE CASCADE,
    created_at TIMESTAMP NOT NULL,
    UNIQUE (resource_group_id, user_id)
);
CREATE INDEX IF NOT EXISTS idx_resource_group_members_user_id
    ON resource_group_members (user_id);

CREATE TABLE IF NOT EXISTS resource_group_site_links (
    id UUID PRIMARY KEY,
    resource_group_id UUID NOT NULL REFERENCES resource_groups (id) ON DELETE CASCADE,
    name VARCHAR NOT NULL,
    remote_public_key VARCHAR NOT NULL,
    remote_endpoint VARCHAR,
    remote_cidrs VARCHAR NOT NULL,
    created_at TIMESTAMP NOT NULL,
    UNIQUE (resource_group_id, name),
    UNIQUE (resource_group_id, remote_public_key)
);
"#;

const DOWN: &str = r#"
DROP TABLE IF EXISTS resource_group_site_links;
DROP INDEX IF EXISTS idx_resource_group_members_user_id;
DROP TABLE IF EXISTS resource_group_members;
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
