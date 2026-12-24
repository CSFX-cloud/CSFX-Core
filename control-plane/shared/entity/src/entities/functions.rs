use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
#[sea_orm(table_name = "functions")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: Uuid,
    pub resource_group_id: Uuid,
    pub name: String,
    pub runtime: String,
    pub handler: Option<String>,
    pub memory_mib: i32,
    pub timeout_seconds: i32,
    pub min_instances: i32,
    pub max_instances: i32,
    pub env_vars: Json,
    pub current_version_id: Option<Uuid>,
    pub revision_id: Uuid,
    pub secret_versions: Option<Json>,
    pub created_at: DateTime,
    pub updated_at: DateTime,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {
    #[sea_orm(
        belongs_to = "super::resource_groups::Entity",
        from = "Column::ResourceGroupId",
        to = "super::resource_groups::Column::Id",
        on_delete = "Cascade"
    )]
    ResourceGroup,
    #[sea_orm(has_many = "super::function_versions::Entity")]
    Versions,
}

impl ActiveModelBehavior for ActiveModel {}
