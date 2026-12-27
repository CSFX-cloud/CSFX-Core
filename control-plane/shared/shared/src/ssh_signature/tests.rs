use super::*;
use test_support::fake_fido::{Authenticator, TOUCHED, UNTOUCHED};

const NAMESPACE: &str = "csfx-test";
const MESSAGE: &str = "request=1\nnode=2\n";

#[test]
fn a_touched_hardware_key_is_identified_by_its_signature() {
    for key in [Authenticator::ed25519(), Authenticator::p256()] {
        let signature = key.sign(NAMESPACE, MESSAGE, TOUCHED);
        assert_eq!(
            verified_hardware_key(&signature, NAMESPACE, MESSAGE),
            Some(key.public_key())
        );
    }
}

#[test]
fn p256_scalars_of_any_length_are_accepted() {
    let key = Authenticator::p256();
    for round in 0..600 {
        let message = format!("round={round}");
        let signature = key.sign(NAMESPACE, &message, TOUCHED);
        assert!(verified_hardware_key(&signature, NAMESPACE, &message).is_some());
    }
}

#[test]
fn a_signature_covers_the_message_the_namespace_and_the_touch() {
    for key in [Authenticator::ed25519(), Authenticator::p256()] {
        let signature = key.sign(NAMESPACE, MESSAGE, TOUCHED);
        assert!(verified_hardware_key(&signature, NAMESPACE, "request=2\n").is_none());
        assert!(verified_hardware_key(&signature, "file", MESSAGE).is_none());
        let untouched = key.sign(NAMESPACE, MESSAGE, UNTOUCHED);
        assert!(verified_hardware_key(&untouched, NAMESPACE, MESSAGE).is_none());
    }
}

#[test]
fn software_keys_and_malformed_envelopes_are_rejected() {
    let software = concat!(
        "-----BEGIN SSH SIGNATURE-----\n",
        "U1NIU0lHAAAAAQAAADMAAAALc3NoLWVkMjU1MTkAAAAg0s5NxYg9UAM6BCo7mHmta4doH1sZZD7OtkHTvcj6/kQAAAAJY3NmeC10ZXN0AAAAAAAAAAZzaGE1MTIAAABTAAAAC3NzaC1lZDI1NTE5AAAAQI08s16492agYirumqim2+iT5/xaXbpF83JdQgJpvn6q66/EW2ASvBxIecy/kGIrw51iKKqEGKrCKh9zfXN27g0=",
        "\n-----END SSH SIGNATURE-----\n"
    );
    let genuine = Authenticator::ed25519().sign(NAMESPACE, MESSAGE, TOUCHED);
    let truncated = genuine.replacen("U1NIU0lH", "U1NIU0lI", 1);
    for bad in ["", "not armored", software, &truncated] {
        assert!(verified_hardware_key(bad, NAMESPACE, MESSAGE).is_none());
    }
}
