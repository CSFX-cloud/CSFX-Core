use std::sync::LazyLock;
use std::time::Duration;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use csfx_agent_api::{SshTrust, SSH_TRUST_PREFIX};
use reqwest::Method;
use serde_json::Value;
use shared::{
    openbao::{OpenBao, OpenBaoError},
    service_identity::{self, Credential},
    ttl_cache::TtlCache,
};
use uuid::Uuid;

use super::ssh_keys;

#[derive(Clone)]
pub struct Keys {
    pub user_ca: String,
    sudo_keys: Vec<String>,
}

const CA_PATH: &str = "csfx-ssh/config/ca";
const SUDO_KEYS_PATH: &str = "csfx-cluster/data/ssh-sudo-keys";
const CACHE_KEY: &str = "trust";
const CACHE_TTL: Duration = Duration::from_secs(300);

static TRUST: LazyLock<TtlCache<Option<Keys>>> = LazyLock::new(|| TtlCache::new(CACHE_TTL));

fn public_key_of(response: &Value) -> Option<String> {
    let key = response["data"]["public_key"].as_str()?.trim();
    (!key.is_empty()).then(|| key.to_string())
}

async fn load(openbao: &OpenBao) -> Result<Option<Keys>, OpenBaoError> {
    let response = openbao.request(Method::GET, CA_PATH, None).await?;
    let Some(user_ca) = response.as_ref().and_then(public_key_of) else {
        return Ok(None);
    };
    let sudo_keys = ssh_keys::registered(openbao, SUDO_KEYS_PATH)
        .await?
        .into_values()
        .collect();
    Ok(Some(Keys { user_ca, sudo_keys }))
}

pub async fn current(openbao: &OpenBao) -> Option<Keys> {
    if let Some(cached) = TRUST.get(CACHE_KEY) {
        return cached;
    }
    let trust = load(openbao)
        .await
        .inspect_err(|error| tracing::warn!(error = %error, "ssh trust unavailable"))
        .ok()
        .flatten();
    TRUST.insert(CACHE_KEY, trust.clone());
    trust
}

fn signed_by(credential: &Credential, trust: &SshTrust) -> anyhow::Result<String> {
    let statement = format!("{SSH_TRUST_PREFIX}{}", serde_json::to_string(trust)?);
    let signature = credential.sign(statement.as_bytes())?;
    Ok([
        statement.as_bytes(),
        &signature,
        credential.chain_pem().as_bytes(),
    ]
    .map(|part| URL_SAFE_NO_PAD.encode(part))
    .join("."))
}

pub fn signed(keys: &Keys, agent_id: Uuid) -> Option<String> {
    let credential = service_identity::current()?;
    let trust = SshTrust {
        agent_id,
        issued_at: chrono::Utc::now().timestamp(),
        user_ca: keys.user_ca.clone(),
        sudo_keys: keys.sudo_keys.clone(),
    };
    signed_by(&credential, &trust)
        .inspect_err(|error| tracing::warn!(error = %error, "ssh trust could not be signed"))
        .ok()
}

#[cfg(test)]
mod tests {
    use super::public_key_of;
    use serde_json::json;

    #[test]
    fn public_key_is_read_from_the_ca_config() {
        let response = json!({"data": {"public_key": "ssh-ed25519 AAAA\n"}});
        assert_eq!(
            public_key_of(&response).as_deref(),
            Some("ssh-ed25519 AAAA")
        );
        assert!(public_key_of(&json!({"data": {"public_key": " "}})).is_none());
        assert!(public_key_of(&json!({})).is_none());
    }
}
