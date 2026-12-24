use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
#[sea_orm(table_name = "function_quotas")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub resource_group_id: Uuid,
    pub max_functions: i32,
    pub max_memory_mib: i64,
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
}

impl ActiveModelBehavior for ActiveModel {}
