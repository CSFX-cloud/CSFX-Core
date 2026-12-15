use anyhow::{anyhow, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use csfx_agent_api::{attestation_qualifying_data, TpmAttestation};
use rustls::{
    pki_types::{pem::PemObject, PrivateKeyDer},
    sign::{Signer, SigningKey},
    SignatureAlgorithm, SignatureScheme,
};
use std::path::Path;
use std::sync::Arc;
use x509_parser::prelude::{FromDer, SubjectPublicKeyInfo};

use super::{tpm, AgentPki, KEY_FILE};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeySource {
    File,
    Tpm,
}

pub fn source() -> KeySource {
    if Path::new(KEY_FILE).exists() || !tpm::available() {
        return KeySource::File;
    }
    KeySource::Tpm
}

pub struct TpmKey {
    point: Vec<u8>,
}

impl TpmKey {
    pub fn load() -> Result<Self> {
        tpm::ensure_key()?;
        let spki = tpm::public_key_der()?;
        let (_, parsed) = SubjectPublicKeyInfo::from_der(&spki)
            .map_err(|error| anyhow!("Invalid TPM public key: {error}"))?;
        Ok(Self {
            point: parsed.subject_public_key.data.to_vec(),
        })
    }
}

impl rcgen::PublicKeyData for TpmKey {
    fn der_bytes(&self) -> &[u8] {
        &self.point
    }

    fn algorithm(&self) -> &'static rcgen::SignatureAlgorithm {
        &rcgen::PKCS_ECDSA_P256_SHA256
    }
}

impl rcgen::SigningKey for TpmKey {
    fn sign(&self, message: &[u8]) -> Result<Vec<u8>, rcgen::Error> {
        tpm::sign(message).map_err(|error| {
            tracing::warn!(error = %error, "TPM: certificate request signature failed");
            rcgen::Error::RemoteKeyError
        })
    }
}

#[derive(Debug)]
struct TpmSigningKey;

#[derive(Debug)]
struct TpmSigner;

impl SigningKey for TpmSigningKey {
    fn choose_scheme(&self, offered: &[SignatureScheme]) -> Option<Box<dyn Signer>> {
        offered
            .contains(&SignatureScheme::ECDSA_NISTP256_SHA256)
            .then(|| Box::new(TpmSigner) as Box<dyn Signer>)
    }

    fn algorithm(&self) -> SignatureAlgorithm {
        SignatureAlgorithm::ECDSA
    }
}

impl Signer for TpmSigner {
    fn sign(&self, message: &[u8]) -> Result<Vec<u8>, rustls::Error> {
        tpm::sign(message).map_err(|error| rustls::Error::General(error.to_string()))
    }

    fn scheme(&self) -> SignatureScheme {
        SignatureScheme::ECDSA_NISTP256_SHA256
    }
}

pub fn tls_signing_key() -> Result<Arc<dyn SigningKey>> {
    if source() == KeySource::Tpm {
        return Ok(Arc::new(TpmSigningKey));
    }
    let key_pem = AgentPki::load_key_pem()?;
    let key = PrivateKeyDer::from_pem_slice(key_pem.as_bytes()).context("Invalid agent key")?;
    rustls::crypto::ring::sign::any_ecdsa_type(&key).context("Unsupported agent key")
}

pub fn attestation(csr_pem: &str) -> Result<Option<TpmAttestation>> {
    if source() != KeySource::Tpm {
        return Ok(None);
    }
    let issued_at = chrono::Utc::now().timestamp();
    let quote = tpm::quote(&attestation_qualifying_data(csr_pem, issued_at))?;
    Ok(Some(TpmAttestation {
        quote: STANDARD.encode(quote.attest),
        signature: STANDARD.encode(quote.signature),
        issued_at,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tpm_signer_only_offers_p256_ecdsa() {
        let key = TpmSigningKey;
        assert!(key
            .choose_scheme(&[SignatureScheme::ECDSA_NISTP256_SHA256])
            .is_some());
        assert!(key.choose_scheme(&[SignatureScheme::ED25519]).is_none());
    }
}
