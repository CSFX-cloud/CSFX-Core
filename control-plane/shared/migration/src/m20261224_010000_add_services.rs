use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

const UP: &str = "CREATE TABLE IF NOT EXISTS services (
     id UUID PRIMARY KEY,
     resource_group_id UUID NOT NULL REFERENCES resource_groups(id) ON DELETE CASCADE,
     name VARCHAR(63) NOT NULL,
     vip VARCHAR(15) NOT NULL,
     selector VARCHAR(255) NOT NULL,
     ports JSONB NOT NULL,
     health_path VARCHAR(255),
     managed_service_id UUID,
     created_at TIMESTAMP NOT NULL,
     UNIQUE (resource_group_id, name),
     UNIQUE (resource_group_id, vip)
 )";

const DOWN: &str = "DROP TABLE IF EXISTS services";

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
