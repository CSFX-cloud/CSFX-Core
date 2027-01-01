use base64::{engine::general_purpose::STANDARD, Engine};
use ring::{
    digest::{digest, SHA256, SHA512},
    signature::{UnparsedPublicKey, VerificationAlgorithm, ECDSA_P256_SHA256_FIXED, ED25519},
};

const ARMOR_BEGIN: &str = "-----BEGIN SSH SIGNATURE-----";
const ARMOR_END: &str = "-----END SSH SIGNATURE-----";
const MAGIC: &[u8] = b"SSHSIG";
const VERSION: u32 = 1;
const HASH_ALGORITHM: &[u8] = b"sha512";
const USER_PRESENT: u8 = 0x01;
const P256_SCALAR_BYTES: usize = 32;

pub(crate) struct WireReader<'a>(pub(crate) &'a [u8]);

impl<'a> WireReader<'a> {
    fn take(&mut self, length: usize) -> Option<&'a [u8]> {
        let (head, tail) = self.0.split_at_checked(length)?;
        self.0 = tail;
        Some(head)
    }

    fn number(&mut self) -> Option<u32> {
        Some(u32::from_be_bytes(self.take(4)?.try_into().ok()?))
    }

    pub(crate) fn string(&mut self) -> Option<&'a [u8]> {
        let length = self.number()?;
        self.take(length as usize)
    }

    fn finish(self) -> Option<()> {
        self.0.is_empty().then_some(())
    }
}

struct HardwareKey<'a> {
    algorithm: &'static dyn VerificationAlgorithm,
    key_type: &'a [u8],
    point: &'a [u8],
    application: &'a [u8],
}

fn hardware_key(blob: &[u8]) -> Option<HardwareKey<'_>> {
    let mut reader = WireReader(blob);
    let key_type = reader.string()?;
    let algorithm: &'static dyn VerificationAlgorithm = match key_type {
        b"sk-ssh-ed25519@openssh.com" => &ED25519,
        b"sk-ecdsa-sha2-nistp256@openssh.com" => {
            (reader.string()? == b"nistp256").then_some(&ECDSA_P256_SHA256_FIXED)?
        }
        _ => return None,
    };
    let key = HardwareKey {
        algorithm,
        key_type,
        point: reader.string()?,
        application: reader.string()?,
    };
    reader.finish()?;
    Some(key)
}

fn fixed_scalar(mpint: &[u8]) -> Option<[u8; P256_SCALAR_BYTES]> {
    let start = mpint.iter().position(|byte| *byte != 0)?;
    let digits = &mpint[start..];
    let mut scalar = [0; P256_SCALAR_BYTES];
    let offset = P256_SCALAR_BYTES.checked_sub(digits.len())?;
    scalar[offset..].copy_from_slice(digits);
    Some(scalar)
}

fn raw_signature(key: &HardwareKey<'_>, encoded: &[u8]) -> Option<Vec<u8>> {
    if key.key_type.starts_with(b"sk-ssh-ed25519") {
        return Some(encoded.to_vec());
    }
    let mut reader = WireReader(encoded);
    let scalars = [
        fixed_scalar(reader.string()?)?,
        fixed_scalar(reader.string()?)?,
    ];
    reader.finish()?;
    Some(scalars.concat())
}

fn put_string(target: &mut Vec<u8>, value: &[u8]) {
    target.extend_from_slice(&(value.len() as u32).to_be_bytes());
    target.extend_from_slice(value);
}

fn signed_data(namespace: &str, message: &str) -> Vec<u8> {
    let mut data = MAGIC.to_vec();
    put_string(&mut data, namespace.as_bytes());
    put_string(&mut data, b"");
    put_string(&mut data, HASH_ALGORITHM);
    put_string(&mut data, digest(&SHA512, message.as_bytes()).as_ref());
    data
}

fn authenticator_data(application: &[u8], presence: &[u8], signed_data: &[u8]) -> Vec<u8> {
    [
        digest(&SHA256, application).as_ref(),
        presence,
        digest(&SHA256, signed_data).as_ref(),
    ]
    .concat()
}

fn dearmor(armored: &str) -> Option<Vec<u8>> {
    let body = armored
        .trim()
        .strip_prefix(ARMOR_BEGIN)?
        .strip_suffix(ARMOR_END)?;
    STANDARD
        .decode(body.split_whitespace().collect::<String>())
        .ok()
}

pub fn verified_hardware_key(armored: &str, namespace: &str, message: &str) -> Option<String> {
    let envelope = dearmor(armored)?;
    let mut reader = WireReader(envelope.strip_prefix(MAGIC)?);
    if reader.number()? != VERSION {
        return None;
    }
    let key_blob = reader.string()?;
    let header_matches = reader.string()? == namespace.as_bytes()
        && reader.string()?.is_empty()
        && reader.string()? == HASH_ALGORITHM;
    let mut signature = WireReader(reader.string()?);
    reader.finish()?;

    let key = hardware_key(key_blob)?;
    let same_type = signature.string()? == key.key_type;
    let raw = raw_signature(&key, signature.string()?)?;
    let presence = signature.0;
    let touched = presence.len() == 5 && presence[0] & USER_PRESENT != 0;
    if !(header_matches && same_type && touched) {
        return None;
    }
    let data = authenticator_data(key.application, presence, &signed_data(namespace, message));
    UnparsedPublicKey::new(key.algorithm, key.point)
        .verify(&data, &raw)
        .ok()?;
    let key_type = std::str::from_utf8(key.key_type).ok()?;
    Some(format!("{key_type} {}", STANDARD.encode(key_blob)))
}

#[cfg(test)]
mod tests;
