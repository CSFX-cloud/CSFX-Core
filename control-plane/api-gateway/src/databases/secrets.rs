use entity::entities::managed_services;
use uuid::Uuid;

use super::backup_storage::{BucketKey, RestoreSource};
use super::plan::{node_name, MAX_NODES};
use super::spec::DatabaseSpec;
use super::{certificate, domain};
use crate::managed_services::children::random_secret;

pub const AUTHORITY: &str = "ca";
pub const SERVER_IDENTITY: &str = "server-identity";
pub const NODE_AUTHORITY: &str = "node-ca";
pub const CERTIFICATE: &str = "certificate";
pub const KEY: &str = "key";
pub const OWNER_PASSWORD: &str = "password";
pub const URL: &str = "database-url";
pub const READ_ONLY_URL: &str = "database-url-read-only";
pub const REPLICATION_PASSWORD: &str = "replication-password";
pub const REWIND_PASSWORD: &str = "rewind-password";
pub const BACKUP_KEY: &str = "backup-key";
pub const BACKUP_SECRET: &str = "backup-secret";
pub const BACKUP_CIPHER: &str = "backup-cipher";
pub const RESTORE_KEY: &str = "restore-key";
pub const RESTORE_SECRET: &str = "restore-secret";
pub const RESTORE_CIPHER: &str = "restore-cipher";
pub const BINDABLE_SECRETS: [&str; 4] = [AUTHORITY, OWNER_PASSWORD, URL, READ_ONLY_URL];

pub const PRIMARY_PORT: u16 = 5432;
pub const REPLICA_PORT: u16 = 5433;

pub fn endpoint_host(resource_group_id: Uuid, name: &str) -> String {
    format!("{name}.{}", domain(resource_group_id))
}

fn url(host: &str, port: u16, spec: &DatabaseSpec, password: &str) -> String {
    format!(
        "postgresql://{}:{password}@{host}:{port}/{}?sslmode=require",
        spec.owner, spec.database
    )
}

pub fn owner_secrets(
    service: &managed_services::Model,
    spec: &DatabaseSpec,
    password: String,
) -> Vec<(&'static str, String)> {
    let host = endpoint_host(service.resource_group_id, &service.name);
    vec![
        (URL, url(&host, PRIMARY_PORT, spec, &password)),
        (READ_ONLY_URL, url(&host, REPLICA_PORT, spec, &password)),
        (OWNER_PASSWORD, password),
    ]
}

pub fn certified_hosts(service: &managed_services::Model) -> Vec<String> {
    let zone = domain(service.resource_group_id);
    let nodes = (0..MAX_NODES).map(|index| format!("{}.{zone}", node_name(&service.name, index)));
    std::iter::once(endpoint_host(service.resource_group_id, &service.name))
        .chain(nodes)
        .collect()
}

pub fn generate(
    service: &managed_services::Model,
    spec: &DatabaseSpec,
    root_ca_pem: &str,
    backup: Option<BucketKey>,
    restore: Option<RestoreSource>,
) -> anyhow::Result<Vec<(&'static str, String)>> {
    let identity = certificate::issue(&service.name, &certified_hosts(service))?;
    let mut secrets = owner_secrets(service, spec, random_secret());
    secrets.extend([
        (AUTHORITY, root_ca_pem.to_string()),
        (NODE_AUTHORITY, identity.authority_pem),
        (CERTIFICATE, identity.certificate_pem),
        (KEY, identity.key_pem),
        (REPLICATION_PASSWORD, random_secret()),
        (REWIND_PASSWORD, random_secret()),
    ]);
    if let Some(key) = backup {
        secrets.extend([
            (BACKUP_KEY, key.id),
            (BACKUP_SECRET, key.secret),
            (BACKUP_CIPHER, random_secret()),
        ]);
    }
    if let Some(source) = restore {
        secrets.extend([
            (RESTORE_KEY, source.key.id),
            (RESTORE_SECRET, source.key.secret),
            (RESTORE_CIPHER, source.cipher),
        ]);
    }
    Ok(secrets)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::databases::spec::tests::spec;

    fn service() -> managed_services::Model {
        managed_services::Model {
            id: Uuid::from_u128(1),
            resource_group_id: Uuid::from_u128(2),
            kind: "database".into(),
            name: "orders".into(),
            spec: serde_json::Value::Null,
            status: "provisioning".into(),
            status_reason: None,
            version: 1,
            observed: None,
            credential_hash: None,
            attempts: 0,
            next_reconcile_at: None,
            locked_until: None,
            lock_owner: None,
            created_at: Default::default(),
            updated_at: None,
        }
    }

    #[test]
    fn workloads_can_bind_the_connection_but_not_the_private_keys() {
        let secrets = generate(&service(), &spec(2), "root", None, None).unwrap();

        let url = &secrets.iter().find(|(name, _)| *name == URL).unwrap().1;
        assert!(
            url.contains("@orders.00000000-0000-0000-0000-000000000002.db.csfx.internal:5432/app")
        );
        for private in [
            SERVER_IDENTITY,
            KEY,
            REPLICATION_PASSWORD,
            REWIND_PASSWORD,
            BACKUP_CIPHER,
        ] {
            assert!(!BINDABLE_SECRETS.contains(&private));
        }
        assert!(!secrets.iter().any(|(name, _)| *name == BACKUP_KEY));
    }
}
