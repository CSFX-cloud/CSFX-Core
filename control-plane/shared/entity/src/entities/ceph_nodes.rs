use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "ceph_nodes")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub agent_id: Uuid,
    pub free_disks: Json,
    pub data_free_bytes: i64,
    pub has_cluster_secrets: bool,
    pub reported_at: chrono::NaiveDateTime,
    pub mon: bool,
    pub osd_id: Option<i32>,
    pub osd_uuid: Option<Uuid>,
    #[serde(skip_serializing)]
    pub osd_key: Option<String>,
    pub osd_device: Option<String>,
    pub osd_file_bytes: Option<i64>,
    pub osd_out: bool,
    pub updated_at: Option<chrono::NaiveDateTime>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {
    #[sea_orm(
        belongs_to = "super::agents::Entity",
        from = "Column::AgentId",
        to = "super::agents::Column::Id",
        on_delete = "Cascade"
    )]
    Agent,
}

impl Related<super::agents::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::Agent.def()
    }
}

impl ActiveModelBehavior for ActiveModel {}
