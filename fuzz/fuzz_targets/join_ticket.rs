#![no_main]

use csfx_agent::join::JoinTicket;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(value) = std::str::from_utf8(data) else {
        return;
    };
    let Ok(ticket) = JoinTicket::parse(value) else {
        return;
    };
    assert!(ticket.gateway_url.starts_with("https://"));
    assert!(ticket.ca_fingerprint.chars().all(|c| c.is_ascii_hexdigit()));
    assert!(matches!(ticket.role.as_str(), "worker" | "master"));
    let _ = ticket.verify_ca(value);
    let _ = ticket.is_foreign_to(Some(value), Some(value));
});
