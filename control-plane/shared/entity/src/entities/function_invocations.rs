use sea_orm::entity::prelude::*;
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize)]
#[sea_orm(table_name = "function_invocations")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: Uuid,
    pub function_id: Uuid,
    pub version_id: Option<Uuid>,
    pub job_id: Option<Uuid>,
    pub source: String,
    pub method: String,
    pub path: String,
    pub status_code: i32,
    pub error: Option<String>,
    pub cold_start: bool,
    pub duration_ms: i64,
    pub memory_mib: i32,
    pub log: String,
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
