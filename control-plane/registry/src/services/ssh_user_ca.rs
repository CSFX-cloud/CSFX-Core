use std::sync::LazyLock;
use std::time::Duration;

use reqwest::Method;
use serde_json::Value;
use shared::{openbao::OpenBao, ttl_cache::TtlCache};

const CA_PATH: &str = "csfx-ssh/config/ca";
const CACHE_KEY: &str = "ca";
const CACHE_TTL: Duration = Duration::from_secs(300);

static USER_CA: LazyLock<TtlCache<Option<String>>> = LazyLock::new(|| TtlCache::new(CACHE_TTL));

fn public_key_of(response: &Value) -> Option<String> {
    let key = response["data"]["public_key"].as_str()?.trim();
    (!key.is_empty()).then(|| key.to_string())
}

pub async fn public_key(openbao: &OpenBao) -> Option<String> {
    if let Some(cached) = USER_CA.get(CACHE_KEY) {
        return cached;
    }
    let key = match openbao.request(Method::GET, CA_PATH, None).await {
        Ok(response) => response.as_ref().and_then(public_key_of),
        Err(error) => {
            tracing::warn!(error = %error, "ssh user ca unavailable");
            None
        }
    };
    USER_CA.insert(CACHE_KEY, key.clone());
    key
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
