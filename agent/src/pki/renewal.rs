use anyhow::{Context, Result};
use std::{sync::Arc, time::Duration};
use tracing::{info, warn};
use uuid::Uuid;

use super::{
    agent_key,
    client_identity::{self, Validity},
    AgentPki,
};
use crate::client::{ApiClient, IssueCertificateRequest, RotateCertificateRequest};

const RETRY_DELAY: Duration = Duration::from_secs(60);

fn renewal_delay(validity: Option<Validity>, now: i64) -> Duration {
    let Some(validity) = validity else {
        return Duration::ZERO;
    };
    let lifetime = validity.not_after - validity.not_before;
    let renew_at = validity.not_after - lifetime / 3;
    Duration::from_secs(u64::try_from(renew_at - now).unwrap_or(0))
}

async fn renew(client: &ApiClient, agent_id: Uuid) -> Result<()> {
    let csr_pem = AgentPki::load_or_generate()?.csr_pem().to_string();
    let attestation = agent_key::attestation(&csr_pem)?;
    let issued = if client_identity::is_valid() {
        let request = RotateCertificateRequest {
            new_csr_pem: csr_pem,
            attestation,
        };
        client.rotate_certificate(agent_id, &request).await?
    } else {
        let request = IssueCertificateRequest {
            csr_pem,
            attestation,
        };
        client.issue_certificate(agent_id, &request).await?
    };
    AgentPki::save_certificate(&issued.certificate_pem, &issued.ca_cert_pem)?;
    client_identity::reload().context("Failed to load the renewed certificate")?;
    client.reconnect()?;
    info!(agent_id = %agent_id, serial = issued.serial_number, expires_at = %issued.expires_at, "PKI: certificate renewed");
    Ok(())
}

async fn run(client: Arc<ApiClient>, agent_id: Uuid) {
    loop {
        let now = chrono::Utc::now().timestamp();
        tokio::time::sleep(renewal_delay(client_identity::validity(), now)).await;
        if let Err(error) = renew(&client, agent_id).await {
            warn!(agent_id = %agent_id, error = %error, "PKI: certificate renewal failed");
            tokio::time::sleep(RETRY_DELAY).await;
        }
    }
}

pub fn spawn(client: Arc<ApiClient>, agent_id: Uuid) {
    tokio::spawn(run(client, agent_id));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renewal_starts_when_a_third_of_the_lifetime_is_left() {
        let validity = Validity {
            not_before: 0,
            not_after: 900,
        };
        assert_eq!(renewal_delay(Some(validity), 0), Duration::from_secs(600));
        assert_eq!(renewal_delay(Some(validity), 700), Duration::ZERO);
        assert_eq!(renewal_delay(None, 0), Duration::ZERO);
    }
}
