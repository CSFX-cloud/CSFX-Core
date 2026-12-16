use anyhow::Result;
use entity::entities::agent_attestation_keys;
use sea_orm::{ActiveModelTrait, DatabaseConnection, EntityTrait, Set};
use uuid::Uuid;

use crate::services::attestation::Quote;

pub async fn find(
    db: &DatabaseConnection,
    agent_id: Uuid,
) -> Result<Option<agent_attestation_keys::Model>> {
    Ok(agent_attestation_keys::Entity::find_by_id(agent_id)
        .one(db)
        .await?)
}

pub async fn pin(
    db: &DatabaseConnection,
    agent_id: Uuid,
    public_key: Vec<u8>,
    quote: Quote,
) -> Result<()> {
    agent_attestation_keys::ActiveModel {
        agent_id: Set(agent_id),
        public_key: Set(public_key),
        pcr_selection: Set(quote.pcr_selection),
        pcr_digest: Set(quote.pcr_digest),
        enrolled_at: Set(chrono::Utc::now().naive_utc()),
    }
    .insert(db)
    .await?;
    Ok(())
}
