use chrono::{DateTime, Duration, Utc};
use csfx_agent_api::ssh_principal;
use reqwest::Method;
use serde_json::json;
use shared::{
    openbao::{OpenBao, OpenBaoError},
    ssh_certificate::{
        ApprovedRequest, SignedCertificate, APPROVAL_NAMESPACE, APPROVAL_WINDOW_MINUTES,
        CERTIFICATE_TTL,
    },
    ssh_public_key,
    ssh_signature::verified_hardware_key,
};
use thiserror::Error;

use super::ssh_keys;

const SIGN_PATH: &str = "csfx-ssh/sign/admin";
const APPROVERS_PATH: &str = "csfx-cluster/data/ssh-approvers";
const MAX_CLOCK_SKEW_SECONDS: i64 = 60;

#[derive(Debug, Error)]
pub enum SigningError {
    #[error("certificate request expired")]
    Expired,
    #[error("unsupported ssh public key")]
    InvalidKey,
    #[error("the approval is not signed by a registered ssh approver")]
    NotApproved,
    #[error("secret store refused the certificate: {0}")]
    Store(#[from] OpenBaoError),
}

fn within_window(expires_at: DateTime<Utc>, now: DateTime<Utc>) -> bool {
    let latest = now
        + Duration::minutes(APPROVAL_WINDOW_MINUTES)
        + Duration::seconds(MAX_CLOCK_SKEW_SECONDS);
    expires_at > now && expires_at <= latest
}

async fn approver(openbao: &OpenBao, request: &ApprovedRequest) -> Result<String, SigningError> {
    let key = verified_hardware_key(&request.signature, APPROVAL_NAMESPACE, &request.statement())
        .ok_or(SigningError::NotApproved)?;
    ssh_keys::registered(openbao, APPROVERS_PATH)
        .await?
        .into_iter()
        .find(|(_, registered)| *registered == key)
        .map(|(name, _)| name)
        .ok_or(SigningError::NotApproved)
}

pub async fn issue(
    openbao: &OpenBao,
    request: &ApprovedRequest,
) -> Result<SignedCertificate, SigningError> {
    if !within_window(request.expires_at, Utc::now()) {
        return Err(SigningError::Expired);
    }
    if ssh_public_key::normalize_user_key(&request.public_key).as_ref() != Some(&request.public_key)
    {
        return Err(SigningError::InvalidKey);
    }
    let approver = approver(openbao, request).await?;
    let body = json!({
        "public_key": request.public_key,
        "valid_principals": ssh_principal(request.agent_id),
        "cert_type": "user",
        "key_id": format!("{}:{}:{approver}", request.requester_id, request.id),
        "ttl": CERTIFICATE_TTL,
    });
    let response = openbao
        .request(Method::POST, SIGN_PATH, Some(&body))
        .await?
        .ok_or(OpenBaoError::Decode)?;
    let data = &response["data"];
    let certificate = data["signed_key"].as_str().ok_or(OpenBaoError::Decode)?;
    shared::audit!(
        request.requester_id,
        "ssh.certificate.issued",
        "agent",
        request.agent_id,
        request_id = request.id,
        approver = approver,
        serial = data["serial_number"].as_str().unwrap_or_default(),
        ttl = CERTIFICATE_TTL,
    );
    Ok(SignedCertificate {
        certificate: certificate.trim().to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approvals_are_only_valid_inside_the_window() {
        let now = Utc::now();
        assert!(within_window(now + Duration::minutes(10), now));
        assert!(!within_window(now, now));
        assert!(!within_window(now + Duration::hours(1), now));
    }
}
