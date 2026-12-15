use entity::entities::{agent_api_keys, agent_certificates, agents};
use rustls::pki_types::{pem::PemObject, CertificateDer};
use sea_orm::{
    ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QuerySelect, RelationTrait,
};
use sha2::{Digest, Sha256};
use uuid::Uuid;

pub fn hash_key(key: &str) -> String {
    hash_bytes(key.as_bytes())
}

pub fn hash_bytes(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub async fn agent_for_key(db: &impl ConnectionTrait, key: &str) -> Result<Option<Uuid>, DbErr> {
    agent_api_keys::Entity::find()
        .join(
            sea_orm::JoinType::InnerJoin,
            agent_api_keys::Relation::Agent.def(),
        )
        .filter(agent_api_keys::Column::KeyHash.eq(hash_key(key)))
        .filter(agent_api_keys::Column::IsActive.eq(true))
        .select_only()
        .column(agents::Column::Id)
        .into_tuple::<Uuid>()
        .one(db)
        .await
}

fn leaf_of(chain_pem: &str) -> Option<CertificateDer<'static>> {
    CertificateDer::pem_slice_iter(chain_pem.as_bytes())
        .next()?
        .ok()
}

pub async fn certificate_is_active(
    db: &impl ConnectionTrait,
    agent_id: Uuid,
    leaf: &[u8],
) -> Result<bool, DbErr> {
    let chains: Vec<String> = agent_certificates::Entity::find()
        .filter(agent_certificates::Column::AgentId.eq(agent_id))
        .filter(agent_certificates::Column::IsActive.eq(true))
        .select_only()
        .column(agent_certificates::Column::CertificatePem)
        .into_tuple()
        .all(db)
        .await?;
    Ok(chains
        .iter()
        .any(|chain| leaf_of(chain).is_some_and(|issued| issued.as_ref() == leaf)))
}

#[cfg(test)]
mod tests {
    use super::{hash_key, leaf_of};

    #[test]
    fn the_leaf_is_the_first_certificate_of_a_chain() {
        let leaf = rcgen::generate_simple_self_signed(vec!["leaf".to_string()]).unwrap();
        let issuer = rcgen::generate_simple_self_signed(vec!["issuer".to_string()]).unwrap();
        let chain = format!("{}\n{}", leaf.cert.pem(), issuer.cert.pem());
        assert_eq!(leaf_of(&chain).unwrap().as_ref(), leaf.cert.der().as_ref());
        assert!(leaf_of("not a certificate").is_none());
    }

    #[test]
    fn hash_is_lowercase_hex_sha256() {
        assert_eq!(
            hash_key("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
