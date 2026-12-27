use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const APPROVAL_NAMESPACE: &str = "csfx-ssh-certificate";
pub const APPROVAL_WINDOW_MINUTES: i64 = 10;
pub const CERTIFICATE_TTL: &str = "15m";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApprovedRequest {
    pub id: Uuid,
    pub requester_id: Uuid,
    pub agent_id: Uuid,
    pub public_key: String,
    pub expires_at: DateTime<Utc>,
    pub signature: String,
}

impl ApprovedRequest {
    pub fn statement(&self) -> String {
        format!(
            "{APPROVAL_NAMESPACE}\nrequest={}\nrequester={}\nnode={}\npublic_key={}\nexpires={}\n",
            self.id,
            self.requester_id,
            self.agent_id,
            self.public_key,
            self.expires_at.timestamp()
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignedCertificate {
    pub certificate: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_statement_names_everything_the_certificate_grants() {
        let request = ApprovedRequest {
            id: Uuid::from_u128(1),
            requester_id: Uuid::from_u128(2),
            agent_id: Uuid::from_u128(3),
            public_key: "ssh-ed25519 AAAA".to_string(),
            expires_at: DateTime::from_timestamp(1_900_000_000, 999_000_000).unwrap(),
            signature: String::new(),
        };
        assert_eq!(
            request.statement(),
            "csfx-ssh-certificate\n\
             request=00000000-0000-0000-0000-000000000001\n\
             requester=00000000-0000-0000-0000-000000000002\n\
             node=00000000-0000-0000-0000-000000000003\n\
             public_key=ssh-ed25519 AAAA\n\
             expires=1900000000\n"
        );
    }
}
