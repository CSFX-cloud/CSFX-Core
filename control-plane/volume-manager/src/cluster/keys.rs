use base64::{engine::general_purpose::STANDARD, Engine};

const CRYPTO_AES: u16 = 1;
const SECRET_LEN: usize = 16;

pub fn generate_secret(created_secs: u32) -> String {
    encode_secret(created_secs, &rand::random::<[u8; SECRET_LEN]>())
}

fn encode_secret(created_secs: u32, secret: &[u8; SECRET_LEN]) -> String {
    let mut bytes = Vec::with_capacity(12 + SECRET_LEN);
    bytes.extend_from_slice(&CRYPTO_AES.to_le_bytes());
    bytes.extend_from_slice(&created_secs.to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&(SECRET_LEN as u16).to_le_bytes());
    bytes.extend_from_slice(secret);
    STANDARD.encode(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_use_the_ceph_aes_key_layout() {
        let encoded = encode_secret(0x5a93_1042, &[7; SECRET_LEN]);
        let raw = STANDARD.decode(&encoded).unwrap();
        assert_eq!(raw.len(), 28);
        assert_eq!(&raw[..2], &[1, 0]);
        assert_eq!(&raw[10..12], &[16, 0]);
        assert_eq!(&raw[12..], &[7; SECRET_LEN]);
        assert!(encoded.starts_with("AQ"));
    }

    #[test]
    fn generated_secrets_differ() {
        assert_ne!(generate_secret(1), generate_secret(1));
    }
}
