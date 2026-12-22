mod access;
mod assertion;
mod shared_secret;

use axum::http::{HeaderMap, HeaderValue};
use reqwest::RequestBuilder;
use rustls::pki_types::{pem::PemObject, CertificateDer};
use std::sync::LazyLock;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::service_identity::{self, service_name};

pub use access::{
    restrict, Caller, RouteCallers, API_GATEWAY, FAILOVER_CONTROLLER, REGISTRY, SCHEDULER,
    SITE_BUILDER,
};
pub use shared_secret::TOKEN_ENV as INTERNAL_TOKEN_ENV;

pub const INTERNAL_TOKEN_HEADER: &str = "x-csfx-internal-token";
pub const SERVICE_CHAIN_HEADER: &str = "x-csfx-service-chain";
const MAX_SKEW_SECONDS: u64 = 60;
pub const GATEWAY_INTERNAL_ADDR_ENV: &str = "GATEWAY_INTERNAL_ADDR";
pub const GATEWAY_INTERNAL_URL_ENV: &str = "API_GATEWAY_INTERNAL_URL";
const DEFAULT_GATEWAY_INTERNAL_ADDR: &str = "127.0.0.1:8020";
const DEFAULT_GATEWAY_INTERNAL_URL: &str = "http://127.0.0.1:8020";

static TRUST_ANCHORS: LazyLock<Vec<CertificateDer<'static>>> = LazyLock::new(|| {
    crate::http::cluster_ca_pem()
        .map(|pem| {
            CertificateDer::pem_slice_iter(pem.as_bytes())
                .filter_map(Result::ok)
                .collect()
        })
        .unwrap_or_default()
});

pub fn gateway_internal_addr() -> String {
    std::env::var(GATEWAY_INTERNAL_ADDR_ENV)
        .unwrap_or_else(|_| DEFAULT_GATEWAY_INTERNAL_ADDR.to_string())
}

pub fn gateway_internal_url() -> String {
    std::env::var(GATEWAY_INTERNAL_URL_ENV)
        .unwrap_or_else(|_| DEFAULT_GATEWAY_INTERNAL_URL.to_string())
}

pub fn start() -> Result<(), String> {
    match crate::openbao::OpenBao::from_environment() {
        Ok(openbao) => {
            service_identity::spawn(openbao);
            Ok(())
        }
        Err(error) if shared_secret::configured().is_some() => {
            tracing::warn!(error = %error, "service identity unavailable, using the shared development token");
            Ok(())
        }
        Err(error) => Err(format!("no service identity is configured: {error}")),
    }
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

fn header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name)?.to_str().ok()
}

fn authorized_caller(headers: &HeaderMap) -> Option<String> {
    let token = header(headers, INTERNAL_TOKEN_HEADER)?;
    let now = unix_now();
    if token.starts_with(assertion::VERSION) {
        let verifier = assertion::Verifier {
            receiver: service_name(),
            anchors: &TRUST_ANCHORS,
            now,
            max_skew: MAX_SKEW_SECONDS,
        };
        return assertion::verify(token, header(headers, SERVICE_CHAIN_HEADER)?, &verifier);
    }
    shared_secret::verify(token, &shared_secret::configured()?, now, MAX_SKEW_SECONDS)
}

pub fn development_token(caller: &str) -> Option<String> {
    shared_secret::configured().map(|secret| shared_secret::sign(&secret, caller, unix_now()))
}

fn sensitive(value: &str) -> Option<HeaderValue> {
    let mut value = HeaderValue::from_str(value).ok()?;
    value.set_sensitive(true);
    Some(value)
}

fn certificate_headers(receiver: &str) -> Option<HeaderMap> {
    let credential = service_identity::current()?;
    let signed = assertion::sign(&credential, service_name(), receiver, unix_now())
        .inspect_err(|error| tracing::warn!(receiver = %receiver, error = %error, "service assertion could not be signed"))
        .ok()?;
    let mut headers = HeaderMap::new();
    headers.insert(INTERNAL_TOKEN_HEADER, sensitive(&signed.token)?);
    headers.insert(
        SERVICE_CHAIN_HEADER,
        HeaderValue::from_str(&signed.chain).ok()?,
    );
    Some(headers)
}

pub fn token_headers(receiver: &str) -> HeaderMap {
    if let Some(headers) = certificate_headers(receiver) {
        return headers;
    }
    let mut headers = HeaderMap::new();
    if let Some(value) = development_token(service_name())
        .as_deref()
        .and_then(sensitive)
    {
        headers.insert(INTERNAL_TOKEN_HEADER, value);
    }
    headers
}

pub trait SignedRequest {
    fn signed(self, receiver: &str) -> Self;
}

impl SignedRequest for RequestBuilder {
    fn signed(self, receiver: &str) -> Self {
        self.headers(token_headers(receiver))
    }
}
