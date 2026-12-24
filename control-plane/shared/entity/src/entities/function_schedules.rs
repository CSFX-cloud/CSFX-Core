use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
#[sea_orm(table_name = "function_schedules")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: Uuid,
    pub function_id: Uuid,
    pub expression: String,
    pub request: Json,
    pub enabled: bool,
    pub next_run_at: DateTime,
    pub last_run_at: Option<DateTime>,
    pub created_at: DateTime,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {
    #[sea_orm(
        belongs_to = "super::functions::Entity",
        from = "Column::FunctionId",
        to = "super::functions::Column::Id",
        on_delete = "Cascade"
    )]
    Function,
}

impl ActiveModelBehavior for ActiveModel {}
