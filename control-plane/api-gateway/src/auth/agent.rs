use crate::{client_certificate::ClientCertificate, AppState};
use axum::{
    extract::FromRequestParts,
    http::{request::Parts, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use shared::ttl_cache::TtlCache;
use std::sync::LazyLock;
use std::time::Duration;
use uuid::Uuid;

const KEY_CACHE_TTL: Duration = Duration::from_secs(5);

static VERIFIED_KEYS: LazyLock<TtlCache<Uuid>> = LazyLock::new(|| TtlCache::new(KEY_CACHE_TTL));

const PROTOCOL_HEADER: &str = "X-Csfx-Agent-Protocol";
const CLIENT_CERTIFICATE_POLICY_ENV: &str = "CSFX_AGENT_CLIENT_CERTIFICATE";
const OPTIONAL_POLICY: &str = "optional";
pub const MIN_AGENT_PROTOCOL: u32 = 1;

pub struct AgentApiKey {
    pub agent_id: Uuid,
}

pub enum AgentRejection {
    Status(StatusCode),
    Protocol(StatusCode, &'static str),
}

impl From<StatusCode> for AgentRejection {
    fn from(status: StatusCode) -> Self {
        Self::Status(status)
    }
}

impl IntoResponse for AgentRejection {
    fn into_response(self) -> Response {
        match self {
            Self::Status(status) => status.into_response(),
            Self::Protocol(status, message) => (status, message).into_response(),
        }
    }
}

fn check_protocol(headers: &HeaderMap) -> Result<(), AgentRejection> {
    let Some(raw) = headers.get(PROTOCOL_HEADER) else {
        return Ok(());
    };
    let version = raw
        .to_str()
        .ok()
        .and_then(|raw| raw.trim().parse::<u32>().ok());
    match version {
        None => Err(AgentRejection::Protocol(
            StatusCode::BAD_REQUEST,
            "invalid agent protocol header",
        )),
        Some(version) if version < MIN_AGENT_PROTOCOL => Err(AgentRejection::Protocol(
            StatusCode::UPGRADE_REQUIRED,
            "agent protocol version is too old, upgrade the agent",
        )),
        Some(_) => Ok(()),
    }
}

fn certificate_required() -> bool {
    std::env::var(CLIENT_CERTIFICATE_POLICY_ENV).map_or(true, |policy| policy != OPTIONAL_POLICY)
}

fn cache_key(key_hash: &str, leaf: Option<&[u8]>) -> String {
    match leaf {
        Some(leaf) => format!("{key_hash}:{}", shared::agent_auth::hash_bytes(leaf)),
        None => key_hash.to_string(),
    }
}

async fn certificate_accepted(
    state: &AppState,
    agent_id: Uuid,
    leaf: Option<&[u8]>,
) -> Result<bool, StatusCode> {
    let Some(leaf) = leaf else {
        return Ok(!certificate_required());
    };
    shared::agent_auth::certificate_is_active(&state.agent_db, agent_id, leaf)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

impl FromRequestParts<AppState> for AgentApiKey {
    type Rejection = AgentRejection;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        check_protocol(&parts.headers)?;
        let raw_key = parts
            .headers
            .get("X-API-Key")
            .and_then(|v| v.to_str().ok())
            .ok_or(StatusCode::UNAUTHORIZED)?;

        let leaf = parts
            .extensions
            .get::<ClientCertificate>()
            .and_then(|certificate| certificate.0.clone());
        let leaf = leaf.as_deref().map(|leaf| leaf.as_ref());
        let cache_key = cache_key(&shared::agent_auth::hash_key(raw_key), leaf);
        if let Some(agent_id) = VERIFIED_KEYS.get(&cache_key) {
            return Ok(AgentApiKey { agent_id });
        }
        let agent_id = shared::agent_auth::agent_for_key(&state.agent_db, raw_key)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .ok_or(StatusCode::UNAUTHORIZED)?;
        if !certificate_accepted(state, agent_id, leaf).await? {
            tracing::warn!(agent_id = %agent_id, presented = leaf.is_some(), "agent request rejected without its active client certificate");
            return Err(AgentRejection::Protocol(
                StatusCode::FORBIDDEN,
                "agent requests require the active agent client certificate",
            ));
        }
        VERIFIED_KEYS.insert(&cache_key, agent_id);

        Ok(AgentApiKey { agent_id })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(value: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        if let Some(value) = value {
            headers.insert(PROTOCOL_HEADER, value.parse().unwrap());
        }
        headers
    }

    fn status(result: Result<(), AgentRejection>) -> Option<StatusCode> {
        match result {
            Err(AgentRejection::Protocol(status, _)) => Some(status),
            _ => None,
        }
    }

    #[test]
    fn cache_entries_are_bound_to_the_presented_certificate() {
        assert_eq!(cache_key("key", None), "key");
        assert_ne!(
            cache_key("key", Some(b"one")),
            cache_key("key", Some(b"two"))
        );
        assert_ne!(cache_key("key", Some(b"one")), cache_key("key", None));
    }

    #[test]
    fn client_certificates_are_required_by_default() {
        assert!(certificate_required());
    }

    #[test]
    fn missing_header_is_accepted_for_old_agents() {
        assert!(check_protocol(&headers(None)).is_ok());
    }

    #[test]
    fn current_and_newer_versions_are_accepted() {
        assert!(check_protocol(&headers(Some("1"))).is_ok());
        assert!(check_protocol(&headers(Some("7"))).is_ok());
    }

    #[test]
    fn versions_below_the_minimum_need_an_upgrade() {
        assert_eq!(
            status(check_protocol(&headers(Some("0")))),
            Some(StatusCode::UPGRADE_REQUIRED)
        );
    }

    #[test]
    fn malformed_versions_are_rejected() {
        assert_eq!(
            status(check_protocol(&headers(Some("abc")))),
            Some(StatusCode::BAD_REQUEST)
        );
    }
}
