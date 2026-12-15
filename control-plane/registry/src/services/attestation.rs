use base64::{engine::general_purpose::STANDARD, Engine};
use csfx_agent_api::{attestation_qualifying_data, TpmAttestation};
use entity::entities::agent_attestation_keys;
use ring::signature::{UnparsedPublicKey, ECDSA_P256_SHA256_ASN1};

const TPM_GENERATED_VALUE: u32 = 0xff54_4347;
const TPM_ST_ATTEST_QUOTE: u16 = 0x8018;
const CLOCK_INFO_AND_FIRMWARE_BYTES: usize = 17 + 8;
const MAX_CLOCK_SKEW_SECONDS: i64 = 300;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum AttestationRejected {
    #[error("attestation is required for this agent")]
    Missing,
    #[error("attestation is stale")]
    Stale,
    #[error("attestation is malformed")]
    Malformed,
    #[error("attestation signature does not match the agent key")]
    Signature,
    #[error("attestation is not bound to this certificate request")]
    Unbound,
    #[error("agent key differs from the pinned attestation key")]
    KeyChanged,
    #[error("platform measurements differ from the pinned state")]
    MeasurementsChanged,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Quote {
    pub extra_data: Vec<u8>,
    pub pcr_selection: Vec<u8>,
    pub pcr_digest: Vec<u8>,
}

struct Reader<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, length: usize) -> Result<&'a [u8], AttestationRejected> {
        let end = self
            .position
            .checked_add(length)
            .filter(|end| *end <= self.bytes.len())
            .ok_or(AttestationRejected::Malformed)?;
        let taken = &self.bytes[self.position..end];
        self.position = end;
        Ok(taken)
    }

    fn u16(&mut self) -> Result<u16, AttestationRejected> {
        Ok(u16::from_be_bytes(
            self.take(2)?
                .try_into()
                .map_err(|_| AttestationRejected::Malformed)?,
        ))
    }

    fn u32(&mut self) -> Result<u32, AttestationRejected> {
        Ok(u32::from_be_bytes(
            self.take(4)?
                .try_into()
                .map_err(|_| AttestationRejected::Malformed)?,
        ))
    }

    fn sized(&mut self) -> Result<&'a [u8], AttestationRejected> {
        let length = usize::from(self.u16()?);
        self.take(length)
    }
}

pub fn parse_quote(bytes: &[u8]) -> Result<Quote, AttestationRejected> {
    let mut reader = Reader { bytes, position: 0 };
    if reader.u32()? != TPM_GENERATED_VALUE || reader.u16()? != TPM_ST_ATTEST_QUOTE {
        return Err(AttestationRejected::Malformed);
    }
    reader.sized()?;
    let extra_data = reader.sized()?.to_vec();
    reader.take(CLOCK_INFO_AND_FIRMWARE_BYTES)?;
    let selection_start = reader.position;
    for _ in 0..reader.u32()? {
        reader.u16()?;
        let select_size = usize::from(reader.take(1)?[0]);
        reader.take(select_size)?;
    }
    let pcr_selection = bytes[selection_start..reader.position].to_vec();
    let pcr_digest = reader.sized()?.to_vec();
    Ok(Quote {
        extra_data,
        pcr_selection,
        pcr_digest,
    })
}

pub struct Evidence<'a> {
    pub public_key: &'a [u8],
    pub csr_pem: &'a str,
    pub attestation: &'a TpmAttestation,
    pub now: i64,
}

pub fn verify(evidence: &Evidence<'_>) -> Result<Quote, AttestationRejected> {
    let attestation = evidence.attestation;
    if (evidence.now - attestation.issued_at).abs() > MAX_CLOCK_SKEW_SECONDS {
        return Err(AttestationRejected::Stale);
    }
    let quote = STANDARD
        .decode(&attestation.quote)
        .map_err(|_| AttestationRejected::Malformed)?;
    let signature = STANDARD
        .decode(&attestation.signature)
        .map_err(|_| AttestationRejected::Malformed)?;
    UnparsedPublicKey::new(&ECDSA_P256_SHA256_ASN1, evidence.public_key)
        .verify(&quote, &signature)
        .map_err(|_| AttestationRejected::Signature)?;
    let parsed = parse_quote(&quote)?;
    if parsed.extra_data != attestation_qualifying_data(evidence.csr_pem, attestation.issued_at) {
        return Err(AttestationRejected::Unbound);
    }
    Ok(parsed)
}

pub fn check_pin(
    pinned: &agent_attestation_keys::Model,
    public_key: &[u8],
    quote: &Quote,
) -> Result<(), AttestationRejected> {
    if pinned.public_key != public_key {
        return Err(AttestationRejected::KeyChanged);
    }
    if pinned.pcr_selection != quote.pcr_selection || pinned.pcr_digest != quote.pcr_digest {
        return Err(AttestationRejected::MeasurementsChanged);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::{
        rand::SystemRandom,
        signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_ASN1_SIGNING},
    };

    const CSR: &str = "csr";
    const NOW: i64 = 1_900_000_000;

    fn quote_bytes(extra_data: &[u8], pcr_digest: &[u8]) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend(TPM_GENERATED_VALUE.to_be_bytes());
        bytes.extend(TPM_ST_ATTEST_QUOTE.to_be_bytes());
        bytes.extend(2u16.to_be_bytes());
        bytes.extend([0xaa, 0xbb]);
        bytes.extend(u16::try_from(extra_data.len()).unwrap().to_be_bytes());
        bytes.extend(extra_data);
        bytes.extend([0u8; CLOCK_INFO_AND_FIRMWARE_BYTES]);
        bytes.extend(1u32.to_be_bytes());
        bytes.extend(0x000bu16.to_be_bytes());
        bytes.extend([3, 0xff, 0x00, 0x00]);
        bytes.extend(u16::try_from(pcr_digest.len()).unwrap().to_be_bytes());
        bytes.extend(pcr_digest);
        bytes
    }

    fn signer() -> EcdsaKeyPair {
        let rng = SystemRandom::new();
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &rng).unwrap();
        EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, pkcs8.as_ref(), &rng).unwrap()
    }

    fn attestation(key: &EcdsaKeyPair, quote: &[u8], issued_at: i64) -> TpmAttestation {
        let signature = key.sign(&SystemRandom::new(), quote).unwrap();
        TpmAttestation {
            quote: STANDARD.encode(quote),
            signature: STANDARD.encode(signature.as_ref()),
            issued_at,
        }
    }

    fn evidence<'a>(key: &'a EcdsaKeyPair, attestation: &'a TpmAttestation) -> Evidence<'a> {
        Evidence {
            public_key: key.public_key().as_ref(),
            csr_pem: CSR,
            attestation,
            now: NOW,
        }
    }

    #[test]
    fn quotes_expose_their_qualifying_data_and_measurements() {
        let quote = parse_quote(&quote_bytes(b"nonce", b"digest")).unwrap();
        assert_eq!(quote.extra_data, b"nonce");
        assert_eq!(quote.pcr_digest, b"digest");
        assert_eq!(quote.pcr_selection, [0, 0, 0, 1, 0, 0x0b, 3, 0xff, 0, 0]);
        assert_eq!(parse_quote(b"short"), Err(AttestationRejected::Malformed));
    }

    #[test]
    fn a_fresh_quote_signed_by_the_agent_key_is_accepted() {
        let key = signer();
        let bound = attestation_qualifying_data(CSR, NOW);
        let signed = attestation(&key, &quote_bytes(&bound, b"pcrs"), NOW);
        assert_eq!(
            verify(&evidence(&key, &signed)).unwrap().pcr_digest,
            b"pcrs"
        );
    }

    #[test]
    fn quotes_from_other_keys_requests_or_times_are_rejected() {
        let key = signer();
        let other = signer();
        let bound = attestation_qualifying_data(CSR, NOW);
        let foreign = attestation(&other, &quote_bytes(&bound, b"pcrs"), NOW);
        assert_eq!(
            verify(&evidence(&key, &foreign)),
            Err(AttestationRejected::Signature)
        );
        let unbound = attestation(&key, &quote_bytes(b"other request", b"pcrs"), NOW);
        assert_eq!(
            verify(&evidence(&key, &unbound)),
            Err(AttestationRejected::Unbound)
        );
        let stale = attestation(&key, &quote_bytes(&bound, b"pcrs"), NOW - 301);
        assert_eq!(
            verify(&evidence(&key, &stale)),
            Err(AttestationRejected::Stale)
        );
    }

    #[test]
    fn pinned_keys_and_measurements_must_not_change() {
        let quote = parse_quote(&quote_bytes(b"nonce", b"pcrs")).unwrap();
        let pinned = agent_attestation_keys::Model {
            agent_id: uuid::Uuid::new_v4(),
            public_key: b"key".to_vec(),
            pcr_selection: quote.pcr_selection.clone(),
            pcr_digest: quote.pcr_digest.clone(),
            enrolled_at: chrono::Utc::now().naive_utc(),
        };
        assert_eq!(check_pin(&pinned, b"key", &quote), Ok(()));
        assert_eq!(
            check_pin(&pinned, b"other", &quote),
            Err(AttestationRejected::KeyChanged)
        );
        let changed = parse_quote(&quote_bytes(b"nonce", b"tampered")).unwrap();
        assert_eq!(
            check_pin(&pinned, b"key", &changed),
            Err(AttestationRejected::MeasurementsChanged)
        );
    }
}
