use std::sync::LazyLock;
use std::time::Duration;

use reqwest::Method;
use shared::{openbao::OpenBao, ttl_cache::TtlCache};

const CA_PATH: &str = "csfx-ssh/config/ca";
const CACHE_KEY: &str = "ca";
const CACHE_TTL: Duration = Duration::from_secs(300);

static USER_CA: LazyLock<TtlCache<String>> = LazyLock::new(|| TtlCache::new(CACHE_TTL));

pub async fn public_key(openbao: &OpenBao) -> Option<String> {
    if let Some(key) = USER_CA.get(CACHE_KEY) {
        return Some(key);
    }
    let response = match openbao.request(Method::GET, CA_PATH, None).await {
        Ok(response) => response?,
        Err(error) => {
            tracing::warn!(error = %error, "ssh user ca unavailable");
            return None;
        }
    };
    let key = response["data"]["public_key"].as_str()?.trim().to_string();
    USER_CA.insert(CACHE_KEY, key.clone());
    Some(key)
}
