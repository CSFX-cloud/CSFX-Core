use anyhow::{bail, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use ring::signature::{UnparsedPublicKey, ED25519};
use serde::{Deserialize, Serialize};
use std::path::Path;

use crate::config::Config;

const STORE_PREFIX: &str = "/nix/store/";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub version: String,
    pub arch: String,
    pub toplevel: String,
    pub bundle: String,
    pub released_at: String,
}

pub fn host_arch() -> String {
    format!("{}-linux", std::env::consts::ARCH)
}

fn decode_key(line: &str) -> Result<Vec<u8>> {
    let (_, key_base64) = line
        .split_once(':')
        .context("release public key must be name:base64")?;
    STANDARD
        .decode(key_base64)
        .context("release public key is not base64")
}

fn signed_by_any(manifest: &[u8], signatures: &[Vec<u8>], keys: &[Vec<u8>]) -> bool {
    keys.iter().any(|key| {
        let key = UnparsedPublicKey::new(&ED25519, key);
        signatures
            .iter()
            .any(|signature| key.verify(manifest, signature).is_ok())
    })
}

pub fn verify_trusted(cfg: &Config, manifest: &[u8], signatures: &str) -> Result<Manifest> {
    let ci_keys = read_keys(&cfg.release_public_key_file)?;
    let offline_keys = read_keys(&cfg.release_offline_public_key_file)?;
    verify(manifest, signatures, &ci_keys, &offline_keys)
}

fn read_keys(path: &Path) -> Result<String> {
    std::fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))
}

fn decode_keys(public_keys: &str) -> Result<Vec<Vec<u8>>> {
    lines(public_keys).map(decode_key).collect()
}

pub fn verify(
    manifest: &[u8],
    signatures: &str,
    ci_keys: &str,
    offline_keys: &str,
) -> Result<Manifest> {
    let ci_keys = decode_keys(ci_keys)?;
    let offline_keys = decode_keys(offline_keys)?;
    if ci_keys.iter().any(|key| offline_keys.contains(key)) {
        bail!("a release key is trusted as both ci and offline key");
    }
    let signatures = lines(signatures)
        .map(|line| {
            STANDARD
                .decode(line)
                .context("manifest signature is not base64")
        })
        .collect::<Result<Vec<_>>>()?;
    if !signed_by_any(manifest, &signatures, &ci_keys) {
        bail!("manifest lacks a valid ci signature");
    }
    if !signed_by_any(manifest, &signatures, &offline_keys) {
        bail!("manifest lacks a valid offline signature");
    }
    let parsed: Manifest =
        serde_json::from_slice(manifest).context("manifest is not valid json")?;
    validate(&parsed)?;
    Ok(parsed)
}

fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines().map(str::trim).filter(|line| !line.is_empty())
}

fn validate(manifest: &Manifest) -> Result<()> {
    let store_name = manifest.toplevel.strip_prefix(STORE_PREFIX);
    if !store_name.is_some_and(|name| !name.is_empty() && !name.contains('/')) {
        bail!(
            "manifest toplevel is not a store path: {}",
            manifest.toplevel
        );
    }
    if manifest.bundle.is_empty() || manifest.bundle.contains('/') {
        bail!(
            "manifest bundle must be a plain file name: {}",
            manifest.bundle
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{Ed25519KeyPair, KeyPair};

    struct Signer {
        pair: Ed25519KeyPair,
        name: &'static str,
    }

    impl Signer {
        fn new(seed: u8, name: &'static str) -> Self {
            let pair = Ed25519KeyPair::from_seed_unchecked(&[seed; 32]).unwrap();
            Self { pair, name }
        }

        fn sign(&self, body: &str) -> String {
            STANDARD.encode(self.pair.sign(body.as_bytes()).as_ref())
        }

        fn public(&self) -> String {
            format!(
                "{}:{}",
                self.name,
                STANDARD.encode(self.pair.public_key().as_ref())
            )
        }
    }

    fn ci() -> Signer {
        Signer::new(7, "ci-1")
    }

    fn offline() -> Signer {
        Signer::new(8, "offline-1")
    }

    fn body(toplevel: &str) -> String {
        format!(
            r#"{{"version":"0.3.0","arch":"x86_64-linux","toplevel":"{toplevel}","bundle":"b.tar.zst","released_at":"now"}}"#
        )
    }

    fn both_signatures(body: &str) -> String {
        format!("{}\n{}\n", ci().sign(body), offline().sign(body))
    }

    #[test]
    fn ci_and_offline_signature_yield_manifest() {
        let body = body("/nix/store/abc-system");
        let manifest = verify(
            body.as_bytes(),
            &both_signatures(&body),
            &ci().public(),
            &offline().public(),
        )
        .unwrap();
        assert_eq!(manifest.version, "0.3.0");
    }

    #[test]
    fn single_signature_is_rejected() {
        let body = body("/nix/store/abc-system");
        let ci_only = ci().sign(&body);
        let offline_only = offline().sign(&body);
        assert!(verify(
            body.as_bytes(),
            &ci_only,
            &ci().public(),
            &offline().public()
        )
        .is_err());
        assert!(verify(
            body.as_bytes(),
            &offline_only,
            &ci().public(),
            &offline().public()
        )
        .is_err());
    }

    #[test]
    fn missing_offline_keys_reject_every_manifest() {
        let body = body("/nix/store/abc-system");
        assert!(verify(body.as_bytes(), &both_signatures(&body), &ci().public(), "").is_err());
    }

    #[test]
    fn key_trusted_in_both_roles_is_rejected() {
        let body = body("/nix/store/abc-system");
        let signature = ci().sign(&body);
        let keys = format!("{}\n{}\n", ci().public(), offline().public());
        assert!(verify(body.as_bytes(), &signature, &keys, &ci().public()).is_err());
        assert!(verify(
            body.as_bytes(),
            &both_signatures(&body),
            &keys,
            &offline().public()
        )
        .is_err());
    }

    #[test]
    fn rotation_accepts_any_trusted_key_per_role() {
        let body = body("/nix/store/abc-system");
        let retired = format!("old-1:{}", STANDARD.encode([9u8; 32]));
        let ci_keys = format!("{retired}\n{}\n", ci().public());
        let signatures = format!("{}\n{}", STANDARD.encode([1u8; 64]), both_signatures(&body));
        assert!(verify(body.as_bytes(), &signatures, &ci_keys, &offline().public()).is_ok());
        assert!(verify(body.as_bytes(), &signatures, &retired, &offline().public()).is_err());
    }

    #[test]
    fn tampered_manifest_is_rejected() {
        let body = body("/nix/store/abc-system");
        let signatures = both_signatures(&body);
        let tampered = body.replace("0.3.0", "0.2.0");
        assert!(verify(
            tampered.as_bytes(),
            &signatures,
            &ci().public(),
            &offline().public()
        )
        .is_err());
    }

    #[test]
    fn non_store_toplevel_is_rejected() {
        let body = body("/tmp/evil");
        assert!(verify(
            body.as_bytes(),
            &both_signatures(&body),
            &ci().public(),
            &offline().public()
        )
        .is_err());
    }
}
