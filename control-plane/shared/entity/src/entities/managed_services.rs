use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "managed_services")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: Uuid,
    pub resource_group_id: Uuid,
    pub kind: String,
    pub name: String,
    pub spec: Json,
    pub status: String,
    pub status_reason: Option<String>,
    pub version: i32,
    pub observed: Option<Json>,
    #[serde(skip_serializing)]
    pub credential_hash: Option<String>,
    pub attempts: i32,
    pub next_reconcile_at: Option<DateTime>,
    pub locked_until: Option<DateTime>,
    pub lock_owner: Option<Uuid>,
    pub created_at: DateTime,
    pub updated_at: Option<DateTime>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
