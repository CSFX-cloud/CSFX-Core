use std::sync::Arc;

use anyhow::{anyhow, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use chrono::{DateTime, Utc};
use rcgen::{CertificateParams, KeyPair, SigningKey, PKCS_ECDSA_P256_SHA256};
use shared::openbao::OpenBao;
use tokio::sync::RwLock;
use uuid::Uuid;

use super::pki::sign_csr;

pub struct SignedTicket {
    pub payload: String,
    pub signature: String,
    pub chain: String,
}

impl SignedTicket {
    pub fn encoded(&self) -> String {
        format!("{}.{}.{}", self.payload, self.signature, self.chain)
    }
}

pub const SIGNER_NAME: &str = "signer.tickets.csfx.invalid";
const SIGNER_PATH: &str = "csfx-pki-tickets/sign/signer";
const SIGNER_TTL: &str = "24h";
const PROXY_TICKET_TTL_SECS: i64 = 60;

struct Credential {
    key: KeyPair,
    chain_pem: String,
    renew_at: DateTime<Utc>,
    expires_at: DateTime<Utc>,
}

#[derive(Default)]
pub struct TicketSigner {
    credential: RwLock<Option<Arc<Credential>>>,
}

impl Credential {
    fn usable(&self, now: DateTime<Utc>) -> bool {
        now + chrono::Duration::seconds(PROXY_TICKET_TTL_SECS) < self.expires_at
    }
}

pub fn ticket_payload(agent_id: Uuid, workload_id: &str, expires_at: DateTime<Utc>) -> String {
    format!("{}.{}.{}", agent_id, workload_id, expires_at.timestamp())
}

async fn request_credential(openbao: &OpenBao) -> Result<Credential> {
    let key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)
        .map_err(|e| anyhow!("Failed to generate ticket signing key: {}", e))?;
    let csr = CertificateParams::new(vec![SIGNER_NAME.to_string()])
        .and_then(|params| params.serialize_request(&key))
        .and_then(|request| request.pem())
        .map_err(|e| anyhow!("Failed to build ticket signer request: {}", e))?;
    let signed = sign_csr(openbao, SIGNER_PATH, &csr, SIGNER_NAME, SIGNER_TTL).await?;
    let issued_at = Utc::now();
    let lifetime = signed.expires_at - issued_at;
    Ok(Credential {
        key,
        chain_pem: signed.chain_pem,
        renew_at: issued_at + lifetime * 2 / 3,
        expires_at: signed.expires_at,
    })
}

impl TicketSigner {
    pub async fn sign_proxy_ticket(
        &self,
        openbao: &OpenBao,
        agent_id: Uuid,
        workload_id: &str,
    ) -> Result<SignedTicket> {
        let expires_at = Utc::now() + chrono::Duration::seconds(PROXY_TICKET_TTL_SECS);
        self.sign(openbao, &ticket_payload(agent_id, workload_id, expires_at))
            .await
    }

    pub async fn sign(&self, openbao: &OpenBao, payload: &str) -> Result<SignedTicket> {
        let credential = self.credential(openbao).await?;
        let signature = credential
            .key
            .sign(payload.as_bytes())
            .map_err(|e| anyhow!("Failed to sign ticket: {}", e))?;
        Ok(SignedTicket {
            payload: URL_SAFE_NO_PAD.encode(payload.as_bytes()),
            signature: URL_SAFE_NO_PAD.encode(signature),
            chain: URL_SAFE_NO_PAD.encode(credential.chain_pem.as_bytes()),
        })
    }

    async fn credential(&self, openbao: &OpenBao) -> Result<Arc<Credential>> {
        let now = Utc::now();
        if let Some(current) = self.credential.read().await.as_ref() {
            if now < current.renew_at {
                return Ok(current.clone());
            }
        }
        let mut slot = self.credential.write().await;
        if let Some(current) = slot.as_ref().filter(|current| now < current.renew_at) {
            return Ok(current.clone());
        }
        match request_credential(openbao).await {
            Ok(fresh) => {
                crate::log_info!("pki", "ticket signer certificate renewed");
                let fresh = Arc::new(fresh);
                *slot = Some(fresh.clone());
                Ok(fresh)
            }
            Err(error) => match slot.as_ref().filter(|current| current.usable(now)) {
                Some(current) => {
                    crate::log_warn!(
                        "pki",
                        &format!("ticket signer renewal failed, reusing current error={error}")
                    );
                    Ok(current.clone())
                }
                None => Err(error),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_names_agent_workload_and_expiry() {
        let agent_id = Uuid::nil();
        let expires_at = DateTime::from_timestamp(1_800_000_000, 0).unwrap();
        assert_eq!(
            ticket_payload(agent_id, "workload-1", expires_at),
            "00000000-0000-0000-0000-000000000000.workload-1.1800000000"
        );
    }

    #[test]
    fn a_credential_close_to_expiry_is_not_reused() {
        let now = Utc::now();
        let credential = Credential {
            key: KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).unwrap(),
            chain_pem: String::new(),
            renew_at: now,
            expires_at: now + chrono::Duration::seconds(30),
        };
        assert!(!credential.usable(now));
        let later = Credential {
            expires_at: now + chrono::Duration::hours(1),
            ..credential
        };
        assert!(later.usable(now));
    }
}
