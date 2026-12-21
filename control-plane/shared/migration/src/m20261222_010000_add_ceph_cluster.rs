use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

const UP: &str = r#"
CREATE TABLE IF NOT EXISTS ceph_nodes (
    agent_id UUID PRIMARY KEY REFERENCES agents(id) ON DELETE CASCADE,
    free_disks JSONB NOT NULL DEFAULT '[]',
    data_free_bytes BIGINT NOT NULL DEFAULT 0,
    has_cluster_secrets BOOLEAN NOT NULL DEFAULT FALSE,
    reported_at TIMESTAMP NOT NULL DEFAULT NOW(),
    mon BOOLEAN NOT NULL DEFAULT FALSE,
    osd_id INTEGER,
    osd_uuid UUID,
    osd_key TEXT,
    osd_device TEXT,
    osd_file_bytes BIGINT,
    osd_out BOOLEAN NOT NULL DEFAULT FALSE,
    updated_at TIMESTAMP
);
CREATE TABLE IF NOT EXISTS ceph_cluster (
    id BOOLEAN PRIMARY KEY DEFAULT TRUE CHECK (id),
    phase TEXT NOT NULL DEFAULT 'inactive',
    fsid TEXT,
    pool_ready BOOLEAN NOT NULL DEFAULT FALSE,
    updated_at TIMESTAMP
);
INSERT INTO ceph_cluster (id) VALUES (TRUE) ON CONFLICT DO NOTHING;
"#;

const DOWN: &str = "DROP TABLE IF EXISTS ceph_cluster; DROP TABLE IF EXISTS ceph_nodes";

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
