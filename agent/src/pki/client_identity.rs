use anyhow::{anyhow, Context, Result};
use rustls::{
    client::ResolvesClientCert,
    pki_types::{pem::PemObject, CertificateDer, PrivateKeyDer},
    sign::{CertifiedKey, SigningKey},
    ClientConfig, RootCertStore, SignatureScheme,
};
use std::sync::{Arc, LazyLock, RwLock};

use super::AgentPki;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Validity {
    pub not_before: i64,
    pub not_after: i64,
}

struct Presented {
    key: Arc<CertifiedKey>,
    validity: Validity,
}

#[derive(Default)]
pub struct ClientIdentity {
    presented: RwLock<Option<Presented>>,
}

impl std::fmt::Debug for ClientIdentity {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("ClientIdentity").finish()
    }
}

static IDENTITY: LazyLock<Arc<ClientIdentity>> = LazyLock::new(Arc::default);

fn validity_of(leaf: &CertificateDer<'_>) -> Result<Validity> {
    let (_, parsed) = x509_parser::parse_x509_certificate(leaf.as_ref())
        .map_err(|error| anyhow!("Invalid agent certificate: {error}"))?;
    Ok(Validity {
        not_before: parsed.validity().not_before.timestamp(),
        not_after: parsed.validity().not_after.timestamp(),
    })
}

fn file_signing_key() -> Result<Arc<dyn SigningKey>> {
    let key_pem = AgentPki::load_key_pem()?;
    let key = PrivateKeyDer::from_pem_slice(key_pem.as_bytes()).context("Invalid agent key")?;
    rustls::crypto::ring::sign::any_ecdsa_type(&key).context("Unsupported agent key")
}

fn certified_key(chain_pem: &str, signer: Arc<dyn SigningKey>) -> Result<Presented> {
    let chain = CertificateDer::pem_slice_iter(chain_pem.as_bytes())
        .collect::<Result<Vec<_>, _>>()
        .context("Invalid agent certificate chain")?;
    let leaf = chain.first().context("Agent certificate chain is empty")?;
    Ok(Presented {
        validity: validity_of(leaf)?,
        key: Arc::new(CertifiedKey::new(chain, signer)),
    })
}

pub fn reload() -> Result<()> {
    let presented = if AgentPki::has_certificate() {
        Some(certified_key(
            &AgentPki::load_cert_pem()?,
            file_signing_key()?,
        )?)
    } else {
        None
    };
    *IDENTITY
        .presented
        .write()
        .map_err(|_| anyhow!("Agent identity lock poisoned"))? = presented;
    Ok(())
}

pub fn validity() -> Option<Validity> {
    IDENTITY
        .presented
        .read()
        .ok()?
        .as_ref()
        .map(|presented| presented.validity)
}

pub fn is_valid() -> bool {
    validity().is_some_and(|validity| validity.not_after > chrono::Utc::now().timestamp())
}

impl ResolvesClientCert for ClientIdentity {
    fn resolve(
        &self,
        _root_hint_subjects: &[&[u8]],
        schemes: &[SignatureScheme],
    ) -> Option<Arc<CertifiedKey>> {
        let presented = self.presented.read().ok()?;
        let presented = presented.as_ref()?;
        let usable = presented.validity.not_after > chrono::Utc::now().timestamp()
            && presented.key.key.choose_scheme(schemes).is_some();
        usable.then(|| presented.key.clone())
    }

    fn has_certs(&self) -> bool {
        true
    }
}

pub fn client_config(ca_pem: &str) -> Result<ClientConfig> {
    let mut roots = RootCertStore::empty();
    for certificate in CertificateDer::pem_slice_iter(ca_pem.as_bytes()) {
        roots
            .add(certificate.context("Invalid cluster CA")?)
            .context("Unusable cluster CA")?;
    }
    Ok(ClientConfig::builder()
        .with_root_certificates(roots)
        .with_client_cert_resolver(IDENTITY.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signed_chain(expiry_year: i32) -> (String, Arc<dyn SigningKey>) {
        crate::client::install_test_crypto_provider();
        let key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
        let mut params = rcgen::CertificateParams::new(vec!["agent".to_string()]).unwrap();
        params.not_after = rcgen::date_time_ymd(expiry_year, 1, 1);
        let pem = params.self_signed(&key).unwrap().pem();
        let der = PrivateKeyDer::from_pem_slice(key.serialize_pem().as_bytes()).unwrap();
        (
            pem,
            rustls::crypto::ring::sign::any_ecdsa_type(&der).unwrap(),
        )
    }

    #[test]
    fn valid_certificates_are_presented_and_expired_ones_are_withheld() {
        let schemes = [SignatureScheme::ECDSA_NISTP256_SHA256];
        let (pem, signer) = signed_chain(2999);
        let identity = ClientIdentity::default();
        *identity.presented.write().unwrap() = Some(certified_key(&pem, signer).unwrap());
        assert!(identity.resolve(&[], &schemes).is_some());
        assert!(identity.resolve(&[], &[SignatureScheme::ED25519]).is_none());

        let (pem, signer) = signed_chain(2000);
        *identity.presented.write().unwrap() = Some(certified_key(&pem, signer).unwrap());
        assert!(identity.resolve(&[], &schemes).is_none());
    }
}
