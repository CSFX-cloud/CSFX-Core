use axum::http::{HeaderMap, Request};
use sha2::{Digest, Sha256};
use std::net::IpAddr;
use tower_governor::key_extractor::{KeyExtractor, PeerIpKeyExtractor};
use tower_governor::GovernorError;
use uuid::Uuid;

use super::jwt::verify_jwt;

#[derive(Debug, Clone, Hash, PartialEq, Eq)]
pub enum RateLimitKey {
    User(Uuid),
    AgentApiKey([u8; 32]),
    Ip(IpAddr),
}

#[derive(Debug, Clone, Copy)]
pub struct ClientIpKeyExtractor;

impl KeyExtractor for ClientIpKeyExtractor {
    type Key = IpAddr;

    fn extract<T>(&self, req: &Request<T>) -> Result<Self::Key, GovernorError> {
        let peer = PeerIpKeyExtractor.extract(req)?;
        if !peer.is_loopback() {
            return Ok(peer);
        }
        Ok(forwarded_ip(req.headers()).unwrap_or(peer))
    }
}

fn forwarded_ip(headers: &HeaderMap) -> Option<IpAddr> {
    let value = headers.get_all("x-forwarded-for").iter().next_back()?;
    value.to_str().ok()?.rsplit(',').next()?.trim().parse().ok()
}

#[derive(Clone)]
pub struct JwtOrIpKeyExtractor {
    fallback: ClientIpKeyExtractor,
}

impl JwtOrIpKeyExtractor {
    pub fn new() -> Self {
        Self {
            fallback: ClientIpKeyExtractor,
        }
    }
}

impl Default for JwtOrIpKeyExtractor {
    fn default() -> Self {
        Self::new()
    }
}

impl KeyExtractor for JwtOrIpKeyExtractor {
    type Key = RateLimitKey;

    fn extract<T>(&self, req: &Request<T>) -> Result<Self::Key, GovernorError> {
        if let Some(user_id) = extract_user_id(req) {
            return Ok(RateLimitKey::User(user_id));
        }

        if let Some(key_hash) = extract_agent_api_key_hash(req) {
            return Ok(RateLimitKey::AgentApiKey(key_hash));
        }

        self.fallback.extract(req).map(RateLimitKey::Ip)
    }
}

fn extract_user_id<T>(req: &Request<T>) -> Option<Uuid> {
    let header = req.headers().get(axum::http::header::AUTHORIZATION)?;
    let value = header.to_str().ok()?;
    let token = value.strip_prefix("Bearer ")?;
    let claims = verify_jwt(token).ok()?;
    Some(claims.claims.user_id)
}

fn extract_agent_api_key_hash<T>(req: &Request<T>) -> Option<[u8; 32]> {
    let header = req.headers().get("X-API-Key")?;
    let raw_key = header.to_str().ok()?;
    let mut hasher = Sha256::new();
    hasher.update(raw_key.as_bytes());
    Some(hasher.finalize().into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::extract::ConnectInfo;
    use std::net::SocketAddr;

    fn client_ip(peer: &str) -> IpAddr {
        let request = Request::builder()
            .header("x-forwarded-for", "198.51.100.1, 203.0.113.9")
            .extension(ConnectInfo(peer.parse::<SocketAddr>().unwrap()))
            .body(())
            .unwrap();
        ClientIpKeyExtractor.extract(&request).unwrap()
    }

    #[test]
    fn forwarded_address_is_trusted_only_from_loopback() {
        assert_eq!(
            client_ip("127.0.0.1:1"),
            "203.0.113.9".parse::<IpAddr>().unwrap()
        );
        assert_eq!(
            client_ip("192.0.2.4:1"),
            "192.0.2.4".parse::<IpAddr>().unwrap()
        );
    }
}
