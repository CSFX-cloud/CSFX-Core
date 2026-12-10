pub const HOST_KEY_TYPES: &[&str] = &[
    "ssh-ed25519",
    "ecdsa-sha2-nistp256",
    "ecdsa-sha2-nistp384",
    "ecdsa-sha2-nistp521",
    "ssh-rsa",
];
pub const HARDWARE_KEY_TYPES: &[&str] = &[
    "sk-ssh-ed25519@openssh.com",
    "sk-ecdsa-sha2-nistp256@openssh.com",
];
pub const USER_KEY_TYPES: &[&str] = &[
    "ssh-ed25519",
    "ecdsa-sha2-nistp256",
    "ecdsa-sha2-nistp384",
    "ecdsa-sha2-nistp521",
    "sk-ssh-ed25519@openssh.com",
    "sk-ecdsa-sha2-nistp256@openssh.com",
];
const MAX_KEY_BODY_BYTES: usize = 1024;

pub fn normalize(raw: &str, allowed_types: &[&str]) -> Option<String> {
    let mut fields = raw.split_whitespace();
    let (key_type, body) = (fields.next()?, fields.next()?);
    let body_valid = body.len() <= MAX_KEY_BODY_BYTES
        && body
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/' | b'='));
    (allowed_types.contains(&key_type) && body_valid).then(|| format!("{key_type} {body}"))
}

pub fn is_hardware_backed(normalized: &str) -> bool {
    normalized
        .split_whitespace()
        .next()
        .is_some_and(|key_type| HARDWARE_KEY_TYPES.contains(&key_type))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_keys_are_reduced_to_type_and_body() {
        assert_eq!(
            normalize(
                "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIabc+/= root@node\n",
                HOST_KEY_TYPES
            )
            .as_deref(),
            Some("ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIabc+/=")
        );
    }

    #[test]
    fn extra_lines_never_survive_normalization() {
        let normalized = normalize(
            "ssh-ed25519 AAAA\n@cert-authority * ssh-ed25519 BBBB",
            HOST_KEY_TYPES,
        )
        .unwrap();
        assert_eq!(normalized, "ssh-ed25519 AAAA");
    }

    #[test]
    fn malformed_or_hostile_keys_are_rejected() {
        for bad in [
            "",
            "ssh-ed25519",
            "unknown-type AAAA",
            "ssh-ed25519 AA;AA",
            &format!("ssh-ed25519 {}", "A".repeat(2000)),
        ] {
            assert!(normalize(bad, HOST_KEY_TYPES).is_none(), "{bad:?}");
        }
    }

    #[test]
    fn user_keys_exclude_rsa_and_detect_hardware_backing() {
        assert!(normalize("ssh-rsa AAAA", USER_KEY_TYPES).is_none());
        let hardware = normalize("sk-ssh-ed25519@openssh.com AAAA me", USER_KEY_TYPES).unwrap();
        assert!(is_hardware_backed(&hardware));
        let software = normalize("ssh-ed25519 AAAA", USER_KEY_TYPES).unwrap();
        assert!(!is_hardware_backed(&software));
        assert!(normalize("sk-ssh-ed25519@openssh.com AAAA", HOST_KEY_TYPES).is_none());
    }
}
