use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

const UP: &str = r#"
ALTER TABLE role
    ADD COLUMN IF NOT EXISTS restrict_resource_groups BOOLEAN NOT NULL DEFAULT FALSE;

CREATE TABLE IF NOT EXISTS role_resource_groups (
    role_id UUID NOT NULL REFERENCES role (id) ON DELETE CASCADE,
    resource_group_id UUID NOT NULL REFERENCES resource_groups (id) ON DELETE CASCADE,
    PRIMARY KEY (role_id, resource_group_id)
);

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
DROP TABLE IF EXISTS role_resource_groups;
ALTER TABLE role DROP COLUMN IF EXISTS restrict_resource_groups;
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
