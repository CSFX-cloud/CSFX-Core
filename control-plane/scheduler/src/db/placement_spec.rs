use entity::entities::workloads;
use sea_orm::{
    ColumnTrait, DatabaseConnection, DbErr, DerivePartialModel, EntityTrait, FromQueryResult,
    QueryFilter,
};
use uuid::Uuid;

#[derive(Debug, Clone, DerivePartialModel, FromQueryResult)]
#[sea_orm(entity = "workloads::Entity")]
pub struct PlacementSpec {
    pub id: Uuid,
    pub resource_group_id: Option<Uuid>,
    pub cpu_millicores: i32,
    pub memory_bytes: i64,
    pub disk_bytes: i64,
    pub spread_key: Option<String>,
    pub topology_spread: String,
    pub replaces_workload_id: Option<Uuid>,
    pub ports: Option<serde_json::Value>,
    pub vm_config: Option<serde_json::Value>,
    pub volume_mounts: Option<serde_json::Value>,
    pub exclude_masters: bool,
}

impl From<workloads::Model> for PlacementSpec {
    fn from(workload: workloads::Model) -> Self {
        Self {
            id: workload.id,
            resource_group_id: workload.resource_group_id,
            cpu_millicores: workload.cpu_millicores,
            memory_bytes: workload.memory_bytes,
            disk_bytes: workload.disk_bytes,
            spread_key: workload.spread_key,
            topology_spread: workload.topology_spread,
            replaces_workload_id: workload.replaces_workload_id,
            ports: workload.ports,
            vm_config: workload.vm_config,
            volume_mounts: workload.volume_mounts,
            exclude_masters: workload.exclude_masters,
        }
    }
}

pub async fn get_by_ids(
    db: &DatabaseConnection,
    workload_ids: &[Uuid],
) -> Result<Vec<PlacementSpec>, DbErr> {
    workloads::Entity::find()
        .filter(workloads::Column::Id.is_in(workload_ids.iter().copied()))
        .into_partial_model()
        .all(db)
        .await
}
