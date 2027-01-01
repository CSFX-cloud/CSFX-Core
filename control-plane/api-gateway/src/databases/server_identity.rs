use chrono::Utc;
use entity::entities::{managed_services, workloads};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use shared::openbao::{OpenBao, OpenBaoError};

use super::guest::{self, Member};
use super::secrets::{certified_hosts, SERVER_IDENTITY};
use crate::vault_store::{self, SecretWrite, VaultScope};
use crate::zone_cert::{self, IssuedCertificate, NameScope};
use crate::{dns_sync, vault_service, AppState};

async fn load(bao: &OpenBao, scope: VaultScope) -> anyhow::Result<Option<IssuedCertificate>> {
    match vault_store::read_secret(bao, scope, SERVER_IDENTITY, None).await {
        Ok(secret) => Ok(Some(serde_json::from_str(&secret.value)?)),
        Err(OpenBaoError::Rejected { status: 404, .. }) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

async fn renew(
    bao: &OpenBao,
    scope: VaultScope,
    hosts: &[String],
) -> anyhow::Result<IssuedCertificate> {
    let zone = dns_sync::zone_from_env();
    let names = NameScope {
        zone: &zone,
        excluded: &[],
    };
    let issued = zone_cert::issue(bao, hosts, &names).await?;
    let secret = SecretWrite {
        value: serde_json::to_string(&issued)?,
        expires_at: None,
    };
    vault_store::write_secret(bao, scope, SERVER_IDENTITY, &secret).await?;
    Ok(issued)
}

pub async fn ensure(
    state: &AppState,
    service: &managed_services::Model,
) -> anyhow::Result<IssuedCertificate> {
    let bao = vault_service::openbao(state)?;
    let scope = VaultScope {
        resource_group_id: service.resource_group_id,
        vault_id: service.id,
    };
    let hosts = certified_hosts(service);
    let stored = load(bao, scope).await?;
    if !zone_cert::needs_issue(stored.as_ref(), &hosts, Utc::now().date_naive()) {
        return stored.ok_or_else(|| anyhow::anyhow!("the database has no certificate"));
    }
    match (renew(bao, scope, &hosts).await, stored) {
        (Ok(issued), _) => {
            tracing::info!(database_id = %service.id, expires_on = %issued.expires_on, "database certificate issued");
            Ok(issued)
        }
        (Err(error), Some(stored)) => {
            tracing::warn!(database_id = %service.id, error = %error, "database certificate not renewed");
            Ok(stored)
        }
        (Err(error), None) => Err(error),
    }
}

fn fingerprint(identity: &IssuedCertificate) -> String {
    shared::hex::encode(&Sha256::digest(&identity.cert_pem))
}

fn is_outdated(identity: &IssuedCertificate, member: &Member) -> bool {
    member.certificate.as_ref() != Some(&fingerprint(identity))
}

pub async fn distribute(
    state: &AppState,
    identity: &IssuedCertificate,
    members: &[Member],
    nodes: &[workloads::Model],
) {
    let arguments = json!({ "certificate": identity.cert_pem, "key": identity.key_pem });
    for member in members
        .iter()
        .filter(|member| is_outdated(identity, member))
    {
        let Some(node) = nodes.iter().find(|node| node.name == member.name) else {
            continue;
        };
        match guest::call_node::<Value>(state, node, "serve-certificate", &arguments).await {
            Ok(_) => tracing::info!(workload_id = %node.id, "database certificate replaced"),
            Err(error) => {
                tracing::warn!(workload_id = %node.id, error = %error, "database certificate not replaced")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity(cert_pem: &str) -> IssuedCertificate {
        IssuedCertificate {
            sans: vec![],
            cert_pem: cert_pem.into(),
            key_pem: "key".into(),
            expires_on: Utc::now().date_naive(),
        }
    }

    fn member(certificate: Option<String>) -> Member {
        serde_json::from_value(json!({
            "name": "db-0", "role": "leader", "state": "running", "timeline": 1,
            "lag_bytes": null, "certificate": certificate,
        }))
        .unwrap()
    }

    #[test]
    fn only_members_with_another_certificate_are_outdated() {
        let (old, new) = (identity("old"), identity("new"));
        assert!(is_outdated(&new, &member(Some(fingerprint(&old)))));
        assert!(is_outdated(&new, &member(None)));
        assert!(!is_outdated(&new, &member(Some(fingerprint(&new)))));
    }

    #[test]
    fn members_never_report_certificates_to_clients() {
        let shown = serde_json::to_value(member(Some("a".into()))).unwrap();
        assert!(shown.get("certificate").is_none());
    }
}
