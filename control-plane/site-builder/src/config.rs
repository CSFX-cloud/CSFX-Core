use anyhow::{Context, Result};
use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

const DEFAULT_KEEP_DEPLOYMENTS: usize = 5;
const DEFAULT_PORT: u16 = 8007;
const DEFAULT_EDGE_PORT: u16 = 8008;
const DEFAULT_BUILD_TIMEOUT_SECS: u64 = 900;
const DIGEST_MARKER: &str = "@sha256:";
const DIGEST_LENGTH: usize = 64;
const DEFAULT_SCHEDULER_URL: &str = "http://localhost:8002";

pub struct Config {
    pub listen_address: IpAddr,
    pub port: u16,
    pub edge_port: u16,
    pub callback_url: String,
    pub secret: String,
    pub builder_image: Option<String>,
    pub registry: Option<String>,
    pub registry_insecure: bool,
    pub registry_mirror: Option<String>,
    pub cluster_ca: Option<String>,
    pub keep_deployments: usize,
    pub scheduler_url: String,
    pub preview_domain: Option<String>,
    pub build_timeout: Duration,
}

fn optional(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

fn flag(name: &str) -> bool {
    matches!(optional(name).as_deref(), Some("1" | "true"))
}

fn parsed<T: std::str::FromStr>(name: &str, default: T) -> Result<T> {
    match optional(name) {
        Some(value) => value
            .parse()
            .map_err(|_| anyhow::anyhow!("{name} is not valid")),
        None => Ok(default),
    }
}

fn is_digest_pinned(image: &str) -> bool {
    image.split_once(DIGEST_MARKER).is_some_and(|(_, digest)| {
        digest.len() == DIGEST_LENGTH && digest.chars().all(|c| c.is_ascii_hexdigit())
    })
}

fn builder_image() -> Option<String> {
    let image = optional("CSFX_SITE_BUILDER_IMAGE");
    let pinned = image.filter(|image| is_digest_pinned(image));
    if pinned.is_none() {
        tracing::error!("builds are disabled: CSFX_SITE_BUILDER_IMAGE is not pinned by digest");
    }
    pinned
}

impl Config {
    pub fn from_environment() -> Result<Self> {
        Ok(Self {
            listen_address: parsed("LISTEN_ADDR", Ipv4Addr::LOCALHOST.into())?,
            port: parsed("SITE_BUILDER_PORT", DEFAULT_PORT)?,
            edge_port: parsed("SITE_EDGE_PORT", DEFAULT_EDGE_PORT)?,
            callback_url: optional("CSFX_SITE_CALLBACK_URL")
                .context("CSFX_SITE_CALLBACK_URL must be set")?
                .trim_end_matches('/')
                .to_string(),
            secret: optional("CSFX_SITE_SECRET").context("CSFX_SITE_SECRET must be set")?,
            builder_image: builder_image(),
            registry: optional("CSFX_SITE_REGISTRY"),
            registry_insecure: flag("CSFX_SITE_REGISTRY_INSECURE"),
            registry_mirror: optional("CSFX_REGISTRY_MIRROR"),
            cluster_ca: shared::http::cluster_ca_pem(),
            keep_deployments: parsed("CSFX_SITE_KEEP_DEPLOYMENTS", DEFAULT_KEEP_DEPLOYMENTS)?,
            scheduler_url: optional("SCHEDULER_SERVICE_URL")
                .unwrap_or_else(|| DEFAULT_SCHEDULER_URL.to_string()),
            preview_domain: optional("CSFX_SITE_PREVIEW_DOMAIN"),
            build_timeout: Duration::from_secs(parsed(
                "CSFX_SITE_BUILD_TIMEOUT_SECS",
                DEFAULT_BUILD_TIMEOUT_SECS,
            )?),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digest_pinned_images_are_accepted() {
        let image = format!(
            "ghcr.io/csfx-cloud/csfx-site-builder@sha256:{}",
            "a".repeat(64)
        );
        assert!(is_digest_pinned(&image));
    }

    #[test]
    fn mutable_tags_and_malformed_digests_are_rejected() {
        assert!(!is_digest_pinned(
            "ghcr.io/csfx-cloud/csfx-site-builder:latest"
        ));
        assert!(!is_digest_pinned(
            "ghcr.io/csfx-cloud/csfx-site-builder@sha256:abc"
        ));
    }
}
