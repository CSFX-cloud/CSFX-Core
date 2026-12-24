use std::collections::HashSet;

use entity::entities::managed_services::{self, Entity as ManagedServices};
use sea_orm::{ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter};
use shared::managed_service_status::DEGRADED;

use crate::db::events;

const EVENT_TYPE: &str = "managed_service_degraded";

pub async fn check(db: &DatabaseConnection) -> anyhow::Result<()> {
    let degraded = ManagedServices::find()
        .filter(managed_services::Column::Status.eq(DEGRADED))
        .all(db)
        .await?;
    let open = events::open_by_service(db).await?;

    for service in degraded.iter().filter(|s| !open.contains_key(&s.id)) {
        let reason = service.status_reason.as_deref().unwrap_or("degraded");
        let message = format!("{} {}: {reason}", service.kind, service.name);
        events::insert_for_service(db, service, EVENT_TYPE, message).await?;
    }
    let still_degraded: HashSet<_> = degraded.iter().map(|service| service.id).collect();
    let recovered = open
        .into_iter()
        .filter(|(service_id, _)| !still_degraded.contains(service_id))
        .map(|(_, event)| event.id)
        .collect();
    events::resolve_many(db, recovered).await
}
