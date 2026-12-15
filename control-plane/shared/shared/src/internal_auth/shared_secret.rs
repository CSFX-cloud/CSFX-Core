use ring::hmac;

pub const VERSION: &str = "v1";
pub const TOKEN_ENV: &str = "CSFX_INTERNAL_TOKEN";

pub fn configured() -> Option<String> {
    std::env::var(TOKEN_ENV)
        .ok()
        .filter(|token| !token.is_empty())
}

fn payload(caller: &str, issued_at: u64) -> String {
    format!("{VERSION}.{caller}.{issued_at}")
}

pub fn sign(secret: &str, caller: &str, issued_at: u64) -> String {
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
    let payload = payload(caller, issued_at);
    let tag = hmac::sign(&key, payload.as_bytes());
    format!("{payload}.{}", crate::hex::encode(tag.as_ref()))
}

pub fn verify(token: &str, secret: &str, now: u64, max_skew: u64) -> Option<String> {
    let mut parts = token.split('.');
    let (version, caller, issued_at, tag) =
        (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() || version != VERSION {
        return None;
    }
    let issued_at: u64 = issued_at.parse().ok()?;
    if now.abs_diff(issued_at) > max_skew {
        return None;
    }
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
    hmac::verify(
        &key,
        payload(caller, issued_at).as_bytes(),
        &crate::hex::decode(tag)?,
    )
    .ok()?;
    Some(caller.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signed_tokens_verify_and_name_the_caller() {
        let token = sign("secret", "scheduler", 1000);
        assert_eq!(
            verify(&token, "secret", 1010, 60).as_deref(),
            Some("scheduler")
        );
    }

    #[test]
    fn tokens_are_rejected_when_wrong_stale_or_tampered() {
        let token = sign("secret", "scheduler", 1000);
        assert!(verify(&token, "other", 1000, 60).is_none());
        assert!(verify(&token, "secret", 1061, 60).is_none());
        assert!(verify(&token, "secret", 939, 60).is_none());
        assert!(verify(&token.replace("scheduler", "registry"), "secret", 1000, 60).is_none());
        assert!(verify("v1.scheduler.1000", "secret", 1000, 60).is_none());
        assert!(verify("secret", "secret", 1000, 60).is_none());
        assert!(verify(&format!("{token}.extra"), "secret", 1000, 60).is_none());
    }
}
