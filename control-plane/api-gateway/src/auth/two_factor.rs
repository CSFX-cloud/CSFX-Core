use sha2::{Digest, Sha256};
use totp_rs::{Algorithm, Secret, TOTP};

const DIGITS: usize = 6;
const STEP_SECONDS: u64 = 30;
const ISSUER: &str = "CSFX-Core";
const RECOVERY_CODE_COUNT: usize = 10;
const RECOVERY_CODE_LENGTH: usize = 16;
const RECOVERY_ALPHABET: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";

fn totp(secret: &str, account: &str) -> Result<TOTP, String> {
    let bytes = Secret::Encoded(secret.to_string())
        .to_bytes()
        .map_err(|error| error.to_string())?;
    TOTP::new(
        Algorithm::SHA1,
        DIGITS,
        0,
        STEP_SECONDS,
        bytes,
        Some(ISSUER.to_string()),
        account.to_string(),
    )
    .map_err(|error| error.to_string())
}

pub fn new_secret(username: &str) -> Result<(String, String), String> {
    let bytes: Vec<u8> = (0..20).map(|_| rand::random::<u8>()).collect();
    let secret = Secret::Raw(bytes).to_encoded().to_string();
    // The otpauth label format reserves the colon as separator.
    let qr_code = totp(&secret, &username.replace(':', "_"))?.get_qr_base64()?;
    Ok((secret, qr_code))
}

pub fn is_totp_code(code: &str) -> bool {
    code.len() == DIGITS && code.bytes().all(|byte| byte.is_ascii_digit())
}

/// Returns the time step the code belongs to, tolerating one step of clock skew.
pub fn matching_step(secret: &str, code: &str, unix_time: u64) -> Result<Option<i64>, String> {
    let totp = totp(secret, "")?;
    let current = unix_time / STEP_SECONDS;
    Ok((current.saturating_sub(1)..=current + 1)
        .find(|step| totp.check(code, step * STEP_SECONDS))
        .map(|step| step as i64))
}

pub fn new_recovery_codes() -> Vec<String> {
    (0..RECOVERY_CODE_COUNT)
        .map(|_| {
            let code: Vec<char> = (0..RECOVERY_CODE_LENGTH)
                .map(|_| RECOVERY_ALPHABET[rand::random_range(0..RECOVERY_ALPHABET.len())] as char)
                .collect();
            code.chunks(4)
                .map(String::from_iter)
                .collect::<Vec<_>>()
                .join("-")
        })
        .collect()
}

pub fn recovery_code_hash(code: &str) -> String {
    let normalized: String = code
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    shared::hex::encode(&Sha256::digest(normalized))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_match_their_own_step_within_one_step_of_skew() {
        let (secret, qr_code) = new_secret("domain:user").unwrap();
        assert!(!qr_code.is_empty());
        let now = 1_900_000_010;
        let step = now / STEP_SECONDS;
        let code = totp(&secret, "").unwrap().generate(now);
        for time in [now - STEP_SECONDS, now, now + STEP_SECONDS] {
            assert_eq!(
                matching_step(&secret, &code, time).unwrap(),
                Some(step as i64)
            );
        }
        assert_eq!(
            matching_step(&secret, &code, now + 2 * STEP_SECONDS).unwrap(),
            None
        );
    }

    #[test]
    fn broken_secrets_are_an_error() {
        assert!(matching_step("not base32!", "123456", 0).is_err());
        assert!(matching_step("JBSWY3DP", "123456", 0).is_err());
    }

    #[test]
    fn recovery_codes_are_unique_and_ignore_formatting() {
        let codes = new_recovery_codes();
        let unique: std::collections::HashSet<_> = codes.iter().collect();
        assert_eq!(unique.len(), RECOVERY_CODE_COUNT);
        assert!(codes.iter().all(|code| !is_totp_code(code)));
        assert_eq!(
            recovery_code_hash(&codes[0]),
            recovery_code_hash(&codes[0].replace('-', " ").to_uppercase())
        );
    }
}
