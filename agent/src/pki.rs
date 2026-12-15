use anyhow::{Context, Result};
use rcgen::{CertificateParams, DnType, KeyPair, PKCS_ECDSA_P256_SHA256};
use std::path::Path;

use agent_key::KeySource;

pub mod agent_key;
pub mod client_identity;
pub mod renewal;
mod tpm;

const KEY_FILE: &str = "/var/lib/csfx-agent/agent.key";
const CSR_FILE: &str = "/var/lib/csfx-agent/agent.csr";
const CERT_FILE: &str = "/var/lib/csfx-agent/agent.crt";
const CA_FILE: &str = "/var/lib/csfx-agent/ca.crt";

pub struct AgentPki {
    csr_pem: String,
}

impl AgentPki {
    pub fn load_or_generate() -> Result<Self> {
        let has_key = Path::new(KEY_FILE).exists() || agent_key::source() == KeySource::Tpm;
        if has_key && Path::new(CSR_FILE).exists() {
            let csr_pem = std::fs::read_to_string(CSR_FILE).context("Failed to read agent CSR")?;

            tracing::info!("PKI: loaded existing keypair and CSR");
            return Ok(Self { csr_pem });
        }

        Self::generate()
    }

    fn request(key: &impl rcgen::SigningKey) -> Result<String> {
        let mut params = CertificateParams::default();
        params
            .distinguished_name
            .push(DnType::OrganizationName, "CS-Foundry");
        params
            .serialize_request(key)
            .context("Failed to serialize CSR")?
            .pem()
            .context("Failed to encode CSR as PEM")
    }

    fn generate() -> Result<Self> {
        let csr_pem = match agent_key::source() {
            KeySource::Tpm => Self::request(&agent_key::TpmKey::load()?)?,
            KeySource::File => {
                let key_pair = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)
                    .context("Failed to generate ECDSA keypair")?;
                let csr_pem = Self::request(&key_pair)?;
                std::fs::write(KEY_FILE, key_pair.serialize_pem())
                    .context("Failed to write agent key")?;
                set_permissions_600(KEY_FILE)?;
                csr_pem
            }
        };
        std::fs::write(CSR_FILE, &csr_pem).context("Failed to write agent CSR")?;
        tracing::info!(source = ?agent_key::source(), "PKI: generated new key and CSR");
        Ok(Self { csr_pem })
    }

    pub fn csr_pem(&self) -> &str {
        &self.csr_pem
    }

    pub fn has_certificate() -> bool {
        Path::new(CERT_FILE).exists() && Path::new(CA_FILE).exists()
    }

    pub fn save_certificate(cert_pem: &str, ca_pem: &str) -> Result<()> {
        std::fs::write(CERT_FILE, cert_pem).context("Failed to write agent certificate")?;
        std::fs::write(CA_FILE, ca_pem).context("Failed to write CA certificate")?;
        tracing::info!("PKI: certificate and CA saved");
        Ok(())
    }

    pub fn clear_certificate() -> Result<()> {
        for file in [CERT_FILE, CA_FILE] {
            match std::fs::remove_file(file) {
                Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
                    return Err(err).with_context(|| format!("Failed to remove {file}"));
                }
                _ => {}
            }
        }
        Ok(())
    }

    pub fn load_cert_pem() -> Result<String> {
        std::fs::read_to_string(CERT_FILE).context("Failed to read agent certificate")
    }

    pub fn load_key_pem() -> Result<String> {
        std::fs::read_to_string(KEY_FILE).context("Failed to read agent key")
    }

    pub fn load_ca_pem() -> Result<String> {
        std::fs::read_to_string(CA_FILE).context("Failed to read CA certificate")
    }
}

#[cfg(unix)]
fn set_permissions_600(path: &str) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let perms = std::fs::Permissions::from_mode(0o600);
    std::fs::set_permissions(path, perms).context("Failed to set file permissions")
}

#[cfg(not(unix))]
fn set_permissions_600(_path: &str) -> Result<()> {
    Ok(())
}
