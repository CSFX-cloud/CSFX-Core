use entity::entities::agents;
use sea_orm::{ColumnTrait, DatabaseConnection, DbErr, EntityTrait, QueryFilter, QuerySelect};
use uuid::Uuid;

pub const STATUS_ONLINE: &str = "Online";
const STATUS_OFFLINE: &str = "Offline";

pub async fn lost_host_address(
    db: &DatabaseConnection,
    agent_id: Uuid,
) -> Result<Option<String>, DbErr> {
    Ok(agents::Entity::find_by_id(agent_id)
        .filter(agents::Column::Status.eq(STATUS_OFFLINE))
        .one(db)
        .await?
        .and_then(|agent| agent.wg_tunnel_ip))
}

pub async fn online_addresses(db: &DatabaseConnection) -> Result<Vec<String>, DbErr> {
    agents::Entity::find()
        .select_only()
        .column(agents::Column::WgTunnelIp)
        .filter(agents::Column::Status.eq(STATUS_ONLINE))
        .filter(agents::Column::WgTunnelIp.is_not_null())
        .into_tuple()
        .all(db)
        .await
}
