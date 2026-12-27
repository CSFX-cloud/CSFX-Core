use std::fmt;
use uuid::Uuid;

const PAYLOAD_PREFIX: &str = "csfx-ssh-trust";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SshTrust {
    pub agent_id: Uuid,
    pub issued_at: i64,
    pub user_ca: String,
}

impl SshTrust {
    pub fn parse(payload: &str) -> Option<Self> {
        let mut parts = payload.splitn(4, '.');
        if parts.next()? != PAYLOAD_PREFIX {
            return None;
        }
        let trust = Self {
            agent_id: parts.next()?.parse().ok()?,
            issued_at: parts.next()?.parse().ok()?,
            user_ca: parts.next()?.to_string(),
        };
        is_single_key(&trust.user_ca).then_some(trust)
    }
}

impl fmt::Display for SshTrust {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{PAYLOAD_PREFIX}.{}.{}.{}",
            self.agent_id, self.issued_at, self.user_ca
        )
    }
}

fn is_single_key(public_key: &str) -> bool {
    !public_key.trim().is_empty() && !public_key.contains(['\n', '\r'])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trust(user_ca: &str) -> SshTrust {
        SshTrust {
            agent_id: Uuid::from_u128(7),
            issued_at: 1_800_000_000,
            user_ca: user_ca.to_string(),
        }
    }

    #[test]
    fn a_payload_survives_the_round_trip() {
        let trust = trust("ssh-ed25519 AAAA ca@cluster.example");
        assert_eq!(SshTrust::parse(&trust.to_string()), Some(trust));
    }

    #[test]
    fn only_a_single_ca_line_is_trusted() {
        for user_ca in ["", " ", "ssh-ed25519 AAAA\nssh-ed25519 BBBB"] {
            assert_eq!(SshTrust::parse(&trust(user_ca).to_string()), None);
        }
    }

    #[test]
    fn proxy_ticket_payloads_are_not_ssh_trust() {
        let agent_id = Uuid::from_u128(7);
        assert_eq!(
            SshTrust::parse(&format!("{agent_id}.workload.1800000000")),
            None
        );
        assert_eq!(SshTrust::parse("csfx-ssh-trust.nobody.1.key"), None);
    }
}
