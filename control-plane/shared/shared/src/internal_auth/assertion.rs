use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use std::time::Duration;

use crate::service_identity::{subject_name, Credential};

pub const VERSION: &str = "v2";
const CHAIN_SEPARATOR: char = ',';

pub struct SignedAssertion {
    pub token: String,
    pub chain: String,
}

fn payload(caller: &str, receiver: &str, issued_at: u64) -> String {
    format!("{VERSION}.{caller}.{receiver}.{issued_at}")
}

pub fn sign(
    credential: &Credential,
    caller: &str,
    receiver: &str,
    issued_at: u64,
) -> anyhow::Result<SignedAssertion> {
    let payload = payload(caller, receiver, issued_at);
    let signature = credential.sign(payload.as_bytes())?;
    let chain = credential
        .chain()
        .iter()
        .map(|certificate| URL_SAFE_NO_PAD.encode(certificate))
        .collect::<Vec<_>>()
        .join(&CHAIN_SEPARATOR.to_string());
    Ok(SignedAssertion {
        token: format!("{payload}.{}", URL_SAFE_NO_PAD.encode(signature)),
        chain,
    })
}

pub struct Verifier<'a> {
    pub receiver: &'a str,
    pub anchors: &'a [CertificateDer<'static>],
    pub now: u64,
    pub max_skew: u64,
}

fn decode_chain(chain: &str) -> Option<Vec<CertificateDer<'static>>> {
    chain
        .split(CHAIN_SEPARATOR)
        .map(|encoded| {
            URL_SAFE_NO_PAD
                .decode(encoded)
                .ok()
                .map(CertificateDer::from)
        })
        .collect()
}

fn verified_by_certificate(
    chain: &[CertificateDer<'static>],
    caller: &str,
    verifier: &Verifier<'_>,
    payload: &str,
    signature: &[u8],
) -> Option<()> {
    let anchors = verifier
        .anchors
        .iter()
        .map(|anchor| webpki::anchor_from_trusted_cert(anchor).ok())
        .collect::<Option<Vec<_>>>()?;
    let (leaf, intermediates) = chain.split_first()?;
    let leaf = webpki::EndEntityCert::try_from(leaf).ok()?;
    let now = UnixTime::since_unix_epoch(Duration::from_secs(verifier.now));
    leaf.verify_for_usage(
        webpki::ALL_VERIFICATION_ALGS,
        &anchors,
        intermediates,
        now,
        webpki::KeyUsage::client_auth(),
        None,
        None,
    )
    .ok()?;
    let name = ServerName::try_from(subject_name(caller)).ok()?;
    leaf.verify_is_valid_for_subject_name(&name).ok()?;
    leaf.verify_signature(
        webpki::ring::ECDSA_P256_SHA256,
        payload.as_bytes(),
        signature,
    )
    .ok()
}

pub fn verify(token: &str, chain: &str, verifier: &Verifier<'_>) -> Option<String> {
    let mut parts = token.split('.');
    let (version, caller, receiver, issued_at, signature) = (
        parts.next()?,
        parts.next()?,
        parts.next()?,
        parts.next()?,
        parts.next()?,
    );
    if parts.next().is_some() || version != VERSION || receiver != verifier.receiver {
        return None;
    }
    let issued_at: u64 = issued_at.parse().ok()?;
    if verifier.now.abs_diff(issued_at) > verifier.max_skew {
        return None;
    }
    let signature = URL_SAFE_NO_PAD.decode(signature).ok()?;
    let chain = decode_chain(chain)?;
    let payload = payload(caller, receiver, issued_at);
    verified_by_certificate(&chain, caller, verifier, &payload, &signature)?;
    Some(caller.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service_identity::tests::TestAuthority;
    use rustls::pki_types::pem::PemObject;

    const NOW: u64 = 1_900_000_000;

    fn anchors(authority: &TestAuthority) -> Vec<CertificateDer<'static>> {
        vec![CertificateDer::from_pem_slice(authority.root_pem.as_bytes()).unwrap()]
    }

    fn verifier<'a>(receiver: &'a str, anchors: &'a [CertificateDer<'static>]) -> Verifier<'a> {
        Verifier {
            receiver,
            anchors,
            now: NOW,
            max_skew: 60,
        }
    }

    #[test]
    fn a_service_is_identified_by_its_own_certificate() {
        let authority = TestAuthority::new();
        let anchors = anchors(&authority);
        let scheduler = authority.credential(&subject_name("scheduler"));
        let signed = sign(&scheduler, "scheduler", "volume-manager", NOW).unwrap();
        let caller = verify(
            &signed.token,
            &signed.chain,
            &verifier("volume-manager", &anchors),
        );
        assert_eq!(caller.as_deref(), Some("scheduler"));
    }

    #[test]
    fn a_service_cannot_act_as_another_service_towards_a_third() {
        let authority = TestAuthority::new();
        let anchors = anchors(&authority);
        let scheduler = authority.credential(&subject_name("scheduler"));
        let forged = sign(&scheduler, "api-gateway", "volume-manager", NOW).unwrap();
        assert!(verify(
            &forged.token,
            &forged.chain,
            &verifier("volume-manager", &anchors)
        )
        .is_none());
    }

    #[test]
    fn assertions_only_reach_their_receiver_in_time() {
        let authority = TestAuthority::new();
        let anchors = anchors(&authority);
        let scheduler = authority.credential(&subject_name("scheduler"));
        let signed = sign(&scheduler, "scheduler", "volume-manager", NOW).unwrap();
        assert!(verify(
            &signed.token,
            &signed.chain,
            &verifier("registry", &anchors)
        )
        .is_none());
        let late = Verifier {
            now: NOW + 61,
            ..verifier("volume-manager", &anchors)
        };
        assert!(verify(&signed.token, &signed.chain, &late).is_none());
        let tampered = signed.token.replace("volume-manager", "registry");
        assert!(verify(&tampered, &signed.chain, &verifier("registry", &anchors)).is_none());
    }

    #[test]
    fn certificates_from_another_authority_are_rejected() {
        let trusted = TestAuthority::new();
        let foreign = TestAuthority::new();
        let anchors = anchors(&trusted);
        let impostor = foreign.credential(&subject_name("scheduler"));
        let signed = sign(&impostor, "scheduler", "volume-manager", NOW).unwrap();
        assert!(verify(
            &signed.token,
            &signed.chain,
            &verifier("volume-manager", &anchors)
        )
        .is_none());
    }
}
