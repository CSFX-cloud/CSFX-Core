use anyhow::{anyhow, Context, Result};
use ring::{
    rand::SystemRandom,
    signature::{EcdsaKeyPair, ECDSA_P256_SHA256_ASN1_SIGNING},
};
use rustls::pki_types::{pem::PemObject, CertificateDer, PrivateKeyDer};
use serde_json::json;
use std::sync::{Arc, OnceLock, RwLock};
use std::time::Duration;

use crate::openbao::OpenBao;

pub const SERVICE_DOMAIN: &str = "services.csfx.invalid";
const ISSUE_PATH_PREFIX: &str = "csfx-pki-services/issue/service-";
const CERTIFICATE_TTL: &str = "1h";
const RETRY_INTERVAL: Duration = Duration::from_secs(15);

static CURRENT: RwLock<Option<Arc<Credential>>> = RwLock::new(None);

pub struct Credential {
    chain: Vec<CertificateDer<'static>>,
    chain_pem: String,
    key: EcdsaKeyPair,
}

impl Credential {
    pub fn from_pem(chain_pem: &str, key_pem: &str) -> Result<Self> {
        let chain = CertificateDer::pem_slice_iter(chain_pem.as_bytes())
            .collect::<Result<Vec<_>, _>>()
            .context("invalid service certificate chain")?;
        if chain.is_empty() {
            return Err(anyhow!("service certificate chain is empty"));
        }
        let PrivateKeyDer::Pkcs8(key) =
            PrivateKeyDer::from_pem_slice(key_pem.as_bytes()).context("invalid service key")?
        else {
            return Err(anyhow!("service key is not pkcs8"));
        };
        let key = EcdsaKeyPair::from_pkcs8(
            &ECDSA_P256_SHA256_ASN1_SIGNING,
            key.secret_pkcs8_der(),
            &SystemRandom::new(),
        )
        .map_err(|error| anyhow!("unusable service key: {error}"))?;
        Ok(Self {
            chain,
            chain_pem: chain_pem.to_string(),
            key,
        })
    }

    pub fn chain(&self) -> &[CertificateDer<'static>] {
        &self.chain
    }

    pub fn chain_pem(&self) -> &str {
        &self.chain_pem
    }

    pub fn sign(&self, message: &[u8]) -> Result<Vec<u8>> {
        self.key
            .sign(&SystemRandom::new(), message)
            .map(|signature| signature.as_ref().to_vec())
            .map_err(|_| anyhow!("service signature failed"))
    }
}

pub fn service_name() -> &'static str {
    static NAME: OnceLock<String> = OnceLock::new();
    NAME.get_or_init(|| {
        std::env::current_exe()
            .ok()
            .and_then(|path| {
                path.file_stem()
                    .map(|stem| stem.to_string_lossy().into_owned())
            })
            .map(|name| {
                name.chars()
                    .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                    .collect::<String>()
            })
            .unwrap_or_else(|| "unknown".to_string())
    })
}

pub fn subject_name(service: &str) -> String {
    format!("{service}.{SERVICE_DOMAIN}")
}

pub fn current() -> Option<Arc<Credential>> {
    CURRENT.read().ok()?.clone()
}

fn install(credential: Credential) {
    if let Ok(mut current) = CURRENT.write() {
        *current = Some(Arc::new(credential));
    }
}

fn renewal_delay(expiration: i64, now: i64) -> Duration {
    Duration::from_secs(u64::try_from((expiration - now) * 2 / 3).unwrap_or(0)).max(RETRY_INTERVAL)
}

async fn issue(openbao: &OpenBao) -> Result<Duration> {
    let service = service_name();
    let request = json!({
        "common_name": subject_name(service),
        "ttl": CERTIFICATE_TTL,
        "private_key_format": "pkcs8",
    });
    let certificate = openbao
        .pki(&format!("{ISSUE_PATH_PREFIX}{service}"), &request)
        .await?;
    let key_pem = certificate
        .private_key_pem
        .as_deref()
        .context("openbao returned no service key")?;
    install(Credential::from_pem(&certificate.chain_pem(), key_pem)?);
    tracing::info!(service = %service, expiration = certificate.expiration, "service certificate issued");
    Ok(renewal_delay(
        certificate.expiration,
        chrono::Utc::now().timestamp(),
    ))
}

pub fn spawn(openbao: OpenBao) {
    tokio::spawn(async move {
        loop {
            let wait = match issue(&openbao).await {
                Ok(renew_in) => renew_in,
                Err(error) => {
                    tracing::warn!(service = %service_name(), error = %error, "service certificate issue failed");
                    RETRY_INTERVAL
                }
            };
            tokio::time::sleep(wait).await;
        }
    });
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub struct TestAuthority {
        pub root_pem: String,
        issuer: rcgen::Issuer<'static, rcgen::KeyPair>,
    }

    impl TestAuthority {
        pub fn new() -> Self {
            let key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
            let mut params = rcgen::CertificateParams::new(Vec::new()).unwrap();
            params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
            let root_pem = params.self_signed(&key).unwrap().pem();
            Self {
                root_pem,
                issuer: rcgen::Issuer::new(params, key),
            }
        }

        pub fn credential(&self, name: &str) -> Credential {
            let key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
            let mut params = rcgen::CertificateParams::new(vec![name.to_string()]).unwrap();
            params.extended_key_usages = vec![rcgen::ExtendedKeyUsagePurpose::ClientAuth];
            let leaf = params.signed_by(&key, &self.issuer).unwrap();
            Credential::from_pem(&leaf.pem(), &key.serialize_pem()).unwrap()
        }
    }

    #[test]
    fn renewal_happens_after_two_thirds_of_the_lifetime() {
        assert_eq!(renewal_delay(3600, 0), Duration::from_secs(2400));
        assert_eq!(renewal_delay(0, 100), RETRY_INTERVAL);
    }

    #[test]
    fn credentials_require_a_chain_and_a_pkcs8_key() {
        let authority = TestAuthority::new();
        let credential = authority.credential("scheduler.services.csfx.invalid");
        assert_eq!(credential.chain().len(), 1);
        assert!(!credential.sign(b"payload").unwrap().is_empty());
        assert!(Credential::from_pem("", "").is_err());
    }
}
