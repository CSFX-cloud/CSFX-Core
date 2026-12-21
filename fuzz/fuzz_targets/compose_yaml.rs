#![no_main]

use libfuzzer_sys::fuzz_target;
use scheduler::services::{compose_parser, compose_redact};

fuzz_target!(|data: &[u8]| {
    let Ok(source) = std::str::from_utf8(data) else {
        return;
    };
    if let Ok(services) = compose_parser::parse_compose(source) {
        assert!(!services.is_empty());
    }
    if let Some(redacted) = compose_redact::redact(source) {
        let _ = compose_redact::restore(&redacted, source);
    }
});
