use anyhow::{bail, Context, Result};
use oci_client::client::{Certificate, CertificateEncoding};
use oci_client::secrets::RegistryAuth;
use oci_client::Reference;
use std::sync::Arc;

use crate::client::ApiClient;

pub const SITE_IMAGE_HOST: &str = "sites.csfx.invalid";
const SITE_REGISTRY_PORT: u16 = 5060;
const ENDPOINT_VARIABLE: &str = "CSFX_SITE_REGISTRY_ENDPOINT";
const DEFAULT_TAG: &str = "latest";

#[derive(Clone)]
pub struct SiteRegistry {
    endpoint: String,
    gateway: Arc<ApiClient>,
}

pub fn endpoint_for(gateway_url: &str, explicit: Option<&str>) -> Option<String> {
    if let Some(endpoint) = explicit.filter(|value| !value.is_empty()) {
        return Some(endpoint.to_string());
    }
    let url = reqwest::Url::parse(gateway_url).ok()?;
    let host = url.host_str()?;
    Some(format!("{host}:{SITE_REGISTRY_PORT}"))
}

pub fn rewrite_host(reference: &Reference, endpoint: &str) -> Result<Reference> {
    let repository = reference.repository().to_string();
    if let Some(digest) = reference.digest() {
        return Ok(Reference::with_digest(
            endpoint.to_string(),
            repository,
            digest.to_string(),
        ));
    }
    let tag = reference.tag().unwrap_or(DEFAULT_TAG).to_string();
    Ok(Reference::with_tag(endpoint.to_string(), repository, tag))
}

impl SiteRegistry {
    pub fn from_gateway(gateway: Arc<ApiClient>) -> Option<Self> {
        let explicit = std::env::var(ENDPOINT_VARIABLE).ok();
        Some(Self {
            endpoint: endpoint_for(gateway.gateway_url(), explicit.as_deref())?,
            gateway,
        })
    }

    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }

    pub async fn auth(&self, repository: &str) -> Result<RegistryAuth> {
        let token = self.gateway.fetch_registry_token(repository).await?;
        Ok(RegistryAuth::Bearer(token))
    }

    pub fn cluster_ca(&self) -> Option<Certificate> {
        self.gateway.ca_pem().map(|pem| Certificate {
            encoding: CertificateEncoding::Pem,
            data: pem.as_bytes().to_vec(),
        })
    }

    pub fn resolve(&self, reference: &Reference) -> Result<Reference> {
        if reference.registry() != SITE_IMAGE_HOST {
            bail!("reference does not point at the site image host");
        }
        rewrite_host(reference, &self.endpoint).context("Invalid site registry reference")
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub(in crate::firecracker) fn registry_at(gateway_url: &str) -> SiteRegistry {
        crate::client::install_test_crypto_provider();
        let gateway = ApiClient::new(gateway_url.to_string(), "pub".to_string(), None, None);
        SiteRegistry::from_gateway(Arc::new(gateway.unwrap())).unwrap()
    }

    #[test]
    fn endpoint_defaults_to_the_gateway_host_on_the_registry_port() {
        assert_eq!(
            endpoint_for("https://10.0.0.5:8000", None).as_deref(),
            Some("10.0.0.5:5060")
        );
        assert_eq!(
            endpoint_for("https://localhost:8000", Some("")).as_deref(),
            Some("localhost:5060")
        );
        assert_eq!(
            endpoint_for("https://10.0.0.5:8000", Some("reg.internal:6000")).as_deref(),
            Some("reg.internal:6000")
        );
        assert!(endpoint_for("not a url", None).is_none());
    }

    #[test]
    fn site_images_are_rewritten_to_the_real_endpoint() {
        let registry = registry_at("https://10.0.0.5:8000");
        let logical: Reference = "sites.csfx.invalid/abc:12345678".parse().unwrap();
        let real = registry.resolve(&logical).unwrap();
        assert_eq!(real.whole(), "10.0.0.5:5060/abc:12345678");
        let other: Reference = "ghcr.io/org/app:1".parse().unwrap();
        assert!(registry.resolve(&other).is_err());
    }

    #[test]
    fn rewrite_preserves_digests_and_defaults_tags() {
        let digest = "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let pinned: Reference = format!("sites.csfx.invalid/abc@{digest}").parse().unwrap();
        let rewritten = rewrite_host(&pinned, "h:1").unwrap();
        assert_eq!(rewritten.registry(), "h:1");
        assert_eq!(rewritten.digest(), Some(digest));
        let untagged: Reference = "sites.csfx.invalid/abc".parse().unwrap();
        assert_eq!(
            rewrite_host(&untagged, "h:1").unwrap().tag(),
            Some("latest")
        );
    }
}
