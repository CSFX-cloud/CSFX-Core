use anyhow::{anyhow, Context, Result};
use chrono::{DateTime, Utc};
use entity::entities::agents;
use rcgen::{CertificateSigningRequestParams, PublicKeyData};
use sea_orm::{DatabaseConnection, EntityTrait};
use serde_json::json;
use shared::{
    bootstrap_tokens::ROLE_MASTER,
    openbao::{OpenBao, PkiCertificate},
};
use uuid::Uuid;

use super::{
    attestation::{self, AttestationRejected, Evidence},
    ticket_signer::{SignedTicket, TicketSigner},
};
use csfx_agent_api::{ssh_trust::SshTrust, TpmAttestation};

pub struct IssuedCertificate {
    pub certificate_pem: String,
    pub serial_number: i64,
    pub expires_at: DateTime<Utc>,
}

pub(crate) struct SignedCertificate {
    pub chain_pem: String,
    pub serial_number: i64,
    pub expires_at: DateTime<Utc>,
}

const AGENT_SIGN_PATH: &str = "csfx-pki-agents/sign";
const AGENT_NAME_SUFFIX: &str = "agents.csfx.invalid";
const AGENT_ROLE: &str = "agent";
const MASTER_ROLE: &str = "master";

pub(crate) fn serial_from_hex(serial: &str) -> Result<i64> {
    let bytes = serial
        .split(':')
        .map(|pair| u8::from_str_radix(pair, 16))
        .collect::<Result<Vec<u8>, _>>()
        .map_err(|e| anyhow!("Invalid certificate serial {serial}: {e}"))?;
    let tail = bytes.iter().rev().take(8).rev();
    let value = tail.fold(0u64, |acc, byte| (acc << 8) | u64::from(*byte));
    Ok((value >> 1) as i64)
}

impl SignedCertificate {
    fn from_pki(certificate: PkiCertificate) -> Result<Self> {
        Ok(Self {
            serial_number: serial_from_hex(&certificate.serial_number)?,
            expires_at: DateTime::from_timestamp(certificate.expiration, 0).ok_or_else(|| {
                anyhow!("Invalid certificate expiration {}", certificate.expiration)
            })?,
            chain_pem: certificate.chain_pem(),
        })
    }
}

pub(crate) async fn sign_csr(
    openbao: &OpenBao,
    path: &str,
    csr_pem: &str,
    common_name: &str,
    ttl: &str,
) -> Result<SignedCertificate> {
    let body = json!({
        "csr": csr_pem,
        "common_name": common_name,
        "ttl": ttl,
        "format": "pem",
    });
    let certificate = openbao
        .pki(path, &body)
        .await
        .with_context(|| format!("OpenBao refused to sign at {path}"))?;
    SignedCertificate::from_pki(certificate)
}

pub(crate) fn agent_common_name(agent_id: Uuid) -> String {
    format!("{agent_id}.{AGENT_NAME_SUFFIX}")
}

pub(crate) fn signing_role(agent_role: Option<&str>) -> &'static str {
    match agent_role {
        Some(ROLE_MASTER) => MASTER_ROLE,
        _ => AGENT_ROLE,
    }
}

pub struct PkiService {
    openbao: OpenBao,
    db: DatabaseConnection,
    cert_ttl: String,
    require_attestation: bool,
    ca_cert_pem: String,
    tickets: TicketSigner,
}

pub struct CertificatePolicy {
    pub ttl: String,
    pub require_attestation: bool,
}

impl PkiService {
    pub fn new(
        db: DatabaseConnection,
        openbao: OpenBao,
        ca_cert_pem: String,
        policy: CertificatePolicy,
    ) -> Self {
        Self {
            openbao,
            db,
            cert_ttl: policy.ttl,
            require_attestation: policy.require_attestation,
            ca_cert_pem,
            tickets: TicketSigner::default(),
        }
    }

    pub fn ca_cert_pem(&self) -> String {
        self.ca_cert_pem.clone()
    }

    async fn agent_role(&self, agent_id: Uuid) -> Result<&'static str> {
        let agent = agents::Entity::find_by_id(agent_id)
            .one(&self.db)
            .await
            .map_err(|e| anyhow!("DB error: {}", e))?;
        Ok(signing_role(
            agent.as_ref().map(|agent| agent.role.as_str()),
        ))
    }

    async fn admit(
        &self,
        agent_id: Uuid,
        csr_pem: &str,
        attestation: Option<&TpmAttestation>,
    ) -> Result<()> {
        let pinned = crate::db::attestation_keys::find(&self.db, agent_id).await?;
        let Some(attestation) = attestation else {
            if pinned.is_some() || self.require_attestation {
                return Err(AttestationRejected::Missing.into());
            }
            return Ok(());
        };
        let public_key = CertificateSigningRequestParams::from_pem(csr_pem)
            .map_err(|e| anyhow!("Invalid CSR PEM: {}", e))?
            .public_key
            .der_bytes()
            .to_vec();
        let quote = attestation::verify(&Evidence {
            public_key: &public_key,
            csr_pem,
            attestation,
            now: Utc::now().timestamp(),
        })?;
        match pinned {
            Some(pinned) => Ok(attestation::check_pin(&pinned, &public_key, &quote)?),
            None => {
                crate::db::attestation_keys::pin(&self.db, agent_id, public_key, quote).await?;
                crate::log_info!(
                    "pki",
                    &format!("Pinned tpm attestation key agent={agent_id}")
                );
                Ok(())
            }
        }
    }

    async fn revoke_previous(&self, agent_id: Uuid) -> Result<()> {
        let Some(previous) = crate::db::certificates::get_active_certificate(&self.db, agent_id)
            .await
            .map_err(|e| anyhow!("DB error: {}", e))?
        else {
            return Ok(());
        };
        crate::db::certificates::revoke_certificate(
            &self.db,
            previous.serial_number,
            agent_id,
            "rotation".to_string(),
        )
        .await
        .map_err(|e| anyhow!("Failed to revoke old cert: {}", e))?;
        crate::log_info!(
            "pki",
            &format!(
                "Revoked old certificate agent={} serial={}",
                agent_id, previous.serial_number
            )
        );
        Ok(())
    }

    pub async fn holds_valid_certificate(&self, agent_id: Uuid) -> Result<bool> {
        let active = crate::db::certificates::get_active_certificate(&self.db, agent_id)
            .await
            .map_err(|e| anyhow!("DB error: {}", e))?;
        Ok(active.is_some_and(|certificate| certificate.expires_at > Utc::now().naive_utc()))
    }

    pub async fn issue_certificate(
        &self,
        agent_id: Uuid,
        csr_pem: &str,
        attestation: Option<&TpmAttestation>,
    ) -> Result<IssuedCertificate> {
        CertificateSigningRequestParams::from_pem(csr_pem)
            .map_err(|e| anyhow!("Invalid CSR PEM: {}", e))?;
        self.admit(agent_id, csr_pem, attestation).await?;
        self.revoke_previous(agent_id).await?;
        let role = self.agent_role(agent_id).await?;
        let signed = sign_csr(
            &self.openbao,
            &format!("{AGENT_SIGN_PATH}/{role}"),
            csr_pem,
            &agent_common_name(agent_id),
            &self.cert_ttl,
        )
        .await?;

        crate::db::certificates::create_certificate(
            &self.db,
            agent_id,
            signed.serial_number,
            signed.chain_pem.clone(),
            csr_pem.to_string(),
            signed.expires_at,
        )
        .await
        .map_err(|e| anyhow!("Failed to store certificate: {}", e))?;

        crate::log_info!(
            "pki",
            &format!(
                "Issued certificate agent={} role={} serial={}",
                agent_id, role, signed.serial_number
            )
        );

        Ok(IssuedCertificate {
            certificate_pem: signed.chain_pem,
            serial_number: signed.serial_number,
            expires_at: signed.expires_at,
        })
    }

    pub async fn revoke_agent_certificate(&self, agent_id: Uuid, reason: String) -> Result<()> {
        let cert = crate::db::certificates::get_active_certificate(&self.db, agent_id)
            .await
            .map_err(|e| anyhow!("DB error: {}", e))?
            .ok_or_else(|| anyhow!("No active certificate for agent: {}", agent_id))?;

        crate::db::certificates::revoke_certificate(&self.db, cert.serial_number, agent_id, reason)
            .await
            .map_err(|e| anyhow!("Failed to revoke certificate: {}", e))?;

        crate::log_info!(
            "pki",
            &format!(
                "Revoked certificate agent={} serial={}",
                agent_id, cert.serial_number
            )
        );

        Ok(())
    }

    pub async fn revoke_active_certificate(&self, agent_id: Uuid, reason: String) -> Result<()> {
        let active = crate::db::certificates::get_active_certificate(&self.db, agent_id)
            .await
            .map_err(|e| anyhow!("DB error: {}", e))?;
        if active.is_none() {
            return Ok(());
        }
        self.revoke_agent_certificate(agent_id, reason).await
    }

    pub async fn build_crl(&self) -> Result<Vec<i64>> {
        crate::db::certificates::get_revoked_serials(&self.db)
            .await
            .map_err(|e| anyhow!("Failed to build CRL: {}", e))
    }

    pub async fn sign_proxy_ticket(
        &self,
        agent_id: Uuid,
        workload_id: &str,
    ) -> Result<SignedTicket> {
        self.tickets
            .sign_proxy_ticket(&self.openbao, agent_id, workload_id)
            .await
    }

    pub async fn sign_ssh_trust(&self, agent_id: Uuid, user_ca: String) -> Result<SignedTicket> {
        let trust = SshTrust {
            agent_id,
            issued_at: Utc::now().timestamp(),
            user_ca,
        };
        self.tickets.sign(&self.openbao, &trust.to_string()).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serial_uses_the_low_bytes_and_stays_positive() {
        assert_eq!(serial_from_hex("01").unwrap(), 0);
        assert_eq!(serial_from_hex("00:00:00:00:00:00:00:04").unwrap(), 2);
        let wide = serial_from_hex("aa:bb:ff:ff:ff:ff:ff:ff:ff:ff").unwrap();
        assert_eq!(wide, i64::MAX);
        assert!(serial_from_hex("zz").is_err());
    }

    #[test]
    fn masters_are_signed_with_the_master_role() {
        assert_eq!(signing_role(Some(ROLE_MASTER)), MASTER_ROLE);
        assert_eq!(signing_role(Some("worker")), AGENT_ROLE);
        assert_eq!(signing_role(None), AGENT_ROLE);
    }

    #[test]
    fn agent_names_live_below_the_constrained_suffix() {
        let agent_id = Uuid::nil();
        assert_eq!(
            agent_common_name(agent_id),
            "00000000-0000-0000-0000-000000000000.agents.csfx.invalid"
        );
    }

    #[test]
    fn signed_certificates_carry_a_numeric_serial_and_expiry() {
        let signed = SignedCertificate::from_pki(PkiCertificate {
            certificate_pem: "leaf".into(),
            issuing_ca_pem: "issuer".into(),
            serial_number: "00:10".into(),
            expiration: 1_900_000_000,
            private_key_pem: None,
        })
        .unwrap();
        assert_eq!(signed.chain_pem, "leaf\nissuer\n");
        assert_eq!(signed.serial_number, 8);
        assert_eq!(signed.expires_at.timestamp(), 1_900_000_000);
    }
}
