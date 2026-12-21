#![no_main]

use arbitrary::Arbitrary;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use csfx_agent::proxy_ticket::{TicketTrust, SIGNER_NAME, TICKETS_CA_NAME, TICKET_HEADER};
use http::{HeaderMap, HeaderValue};
use libfuzzer_sys::fuzz_target;
use rcgen::{
    BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair,
    SigningKey,
};
use std::sync::OnceLock;

struct Fixture {
    trust: TicketTrust,
    signer: KeyPair,
    chain: String,
}

#[derive(Arbitrary, Debug)]
struct Input {
    agent: String,
    scope: String,
    expires_at: i64,
    raw_payload: Option<Vec<u8>>,
    raw_header: Vec<u8>,
}

fn authority_params(name: &str) -> CertificateParams {
    let mut params = CertificateParams::default();
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    params.distinguished_name.push(DnType::CommonName, name);
    params
}

fn build_fixture() -> Fixture {
    let root_key = KeyPair::generate().expect("root key");
    let root_params = authority_params("CSFX Root CA");
    let root_pem = root_params.self_signed(&root_key).expect("root").pem();
    let root = Issuer::new(root_params, root_key);
    let tickets_key = KeyPair::generate().expect("tickets key");
    let tickets_params = authority_params(TICKETS_CA_NAME);
    let tickets = tickets_params
        .signed_by(&tickets_key, &root)
        .expect("tickets authority");
    let tickets_issuer = Issuer::new(tickets_params, tickets_key);
    let signer = KeyPair::generate().expect("signer key");
    let mut leaf_params =
        CertificateParams::new(vec![SIGNER_NAME.to_string()]).expect("signer params");
    leaf_params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ClientAuth];
    let leaf = leaf_params
        .signed_by(&signer, &tickets_issuer)
        .expect("signer certificate");
    Fixture {
        trust: TicketTrust::from_pem(&root_pem).expect("trust anchor"),
        signer,
        chain: format!("{}{}", leaf.pem(), tickets.pem()),
    }
}

fn fixture() -> &'static Fixture {
    static FIXTURE: OnceLock<Fixture> = OnceLock::new();
    FIXTURE.get_or_init(build_fixture)
}

fn encode(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

fn signed_ticket(fixture: &Fixture, payload: &[u8]) -> String {
    let signature = fixture.signer.sign(payload).expect("sign payload");
    format!(
        "{}.{}.{}",
        encode(payload),
        encode(&signature),
        encode(fixture.chain.as_bytes())
    )
}

fn verify(fixture: &Fixture, header: &str, scope: &str, agent: &str) -> bool {
    let Ok(value) = HeaderValue::from_str(header) else {
        return false;
    };
    let mut headers = HeaderMap::new();
    headers.insert(TICKET_HEADER, value);
    fixture.trust.verify(&headers, scope, agent).is_ok()
}

fuzz_target!(|input: Input| {
    let fixture = fixture();
    let payload = input.raw_payload.clone().unwrap_or_else(|| {
        format!("{}.{}.{}", input.agent, input.scope, input.expires_at).into_bytes()
    });
    let accepted = verify(
        fixture,
        &signed_ticket(fixture, &payload),
        &input.scope,
        &input.agent,
    );
    if accepted {
        let text = std::str::from_utf8(&payload).expect("accepted payload is utf8");
        let mut parts = text.splitn(3, '.');
        assert_eq!(parts.next(), Some(input.agent.as_str()));
        assert_eq!(parts.next(), Some(input.scope.as_str()));
        let expires_at: i64 = parts.next().expect("expiry").parse().expect("timestamp");
        assert!(expires_at >= 0);
    }
    if let Ok(value) = HeaderValue::from_bytes(&input.raw_header) {
        let mut headers = HeaderMap::new();
        headers.insert(TICKET_HEADER, value);
        assert!(fixture
            .trust
            .verify(&headers, &input.scope, &input.agent)
            .is_err());
    }
});
