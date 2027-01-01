use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};
use rcgen::{
    BasicConstraints, CertificateParams, CertificateSigningRequestParams, DnType,
    ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair, KeyUsagePurpose, SanType,
};
use serde_json::{json, Value};

struct Authority {
    issuer: Issuer<'static, KeyPair>,
    certificate_pem: String,
}

fn authority() -> &'static Authority {
    static AUTHORITY: OnceLock<Authority> = OnceLock::new();
    AUTHORITY.get_or_init(|| {
        let key = KeyPair::generate().expect("test ca key");
        let mut params = CertificateParams::default();
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        params.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
        params
            .distinguished_name
            .push(DnType::CommonName, "CSFX Test CA");
        let certificate = params.self_signed(&key).expect("test ca certificate");
        Authority {
            certificate_pem: certificate.pem(),
            issuer: Issuer::new(params, key),
        }
    })
}

fn next_serial() -> String {
    static SERIAL: AtomicU64 = AtomicU64::new(0);
    let base = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos() as u64;
    (base ^ SERIAL.fetch_add(1, Ordering::Relaxed))
        .to_be_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<Vec<_>>()
        .join(":")
}

pub fn root_pem() -> &'static str {
    &authority().certificate_pem
}

fn ttl(body: &Value) -> Duration {
    let hours = body["ttl"]
        .as_str()
        .and_then(|ttl| ttl.strip_suffix('h'))
        .and_then(|hours| hours.parse().ok())
        .unwrap_or(24);
    Duration::from_secs(hours * 3600)
}

fn subject_names(body: &Value) -> Vec<SanType> {
    let common_name = body["common_name"].as_str().unwrap_or_default();
    let alt_names = body["alt_names"].as_str().unwrap_or_default();
    let ip_sans = body["ip_sans"].as_str().unwrap_or_default();
    let dns = std::iter::once(common_name)
        .chain(alt_names.split(','))
        .filter(|name| !name.is_empty())
        .filter_map(|name| name.to_string().try_into().ok().map(SanType::DnsName));
    let ips = ip_sans
        .split(',')
        .filter_map(|ip| ip.parse().ok().map(SanType::IpAddress));
    dns.chain(ips).collect()
}

fn leaf_params(body: &Value, expires: SystemTime) -> CertificateParams {
    let mut params = CertificateParams::default();
    params.distinguished_name.push(
        DnType::CommonName,
        body["common_name"].as_str().unwrap_or_default(),
    );
    params.subject_alt_names = subject_names(body);
    params.extended_key_usages = vec![
        ExtendedKeyUsagePurpose::ServerAuth,
        ExtendedKeyUsagePurpose::ClientAuth,
    ];
    params.not_after = expires.into();
    params
}

fn signed(body: &Value, private_key: Option<&KeyPair>) -> Value {
    let expires = SystemTime::now() + ttl(body);
    let params = leaf_params(body, expires);
    let certificate = match private_key {
        Some(key) => params.signed_by(key, &authority().issuer),
        None => {
            let request =
                CertificateSigningRequestParams::from_pem(body["csr"].as_str().unwrap_or_default())
                    .expect("valid csr");
            params.signed_by(&request.public_key, &authority().issuer)
        }
    }
    .expect("signed certificate");
    let expiration = expires.duration_since(UNIX_EPOCH).unwrap().as_secs();
    json!({"data": {
        "certificate": certificate.pem(),
        "issuing_ca": root_pem(),
        "ca_chain": [root_pem()],
        "serial_number": next_serial(),
        "expiration": expiration,
        "private_key": private_key.map(KeyPair::serialize_pem),
    }})
}

pub const SSH_USER_CA: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIFakeUserCa";
pub const SSH_APPROVER: &str = "alice";

fn ssh_respond(path: &str, body: &Value) -> Option<Value> {
    if path == "csfx-ssh/config/ca" {
        return Some(json!({"data": {"public_key": SSH_USER_CA}}));
    }
    if path == "csfx-cluster/data/ssh-approvers" {
        let key = crate::fake_fido::registered_approver().public_key();
        return Some(json!({"data": {"data": {SSH_APPROVER: key}}}));
    }
    path.strip_prefix("csfx-ssh/sign/")?;
    let principals = body["valid_principals"].as_str().unwrap_or_default();
    Some(json!({"data": {
        "signed_key": format!("ssh-ed25519-cert-v01@openssh.com AAAA principals={principals}\n"),
        "serial_number": next_serial(),
    }}))
}

pub fn respond(path: &str, body: &Value) -> Option<Value> {
    if let Some(reply) = ssh_respond(path, body) {
        return Some(reply);
    }
    let (_, operation) = path.strip_prefix("csfx-pki-")?.split_once('/')?;
    if operation.starts_with("sign/") {
        return Some(signed(body, None));
    }
    if operation.starts_with("issue/") {
        let key = KeyPair::generate().expect("leaf key");
        return Some(signed(body, Some(&key)));
    }
    None
}

async fn handle(uri: axum::http::Uri, body: axum::body::Bytes) -> Response {
    let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let path = uri.path().trim_start_matches("/v1/");
    if path == "auth/approle/login" {
        let auth = json!({"auth": {"client_token": "fake-token", "lease_duration": 3600}});
        return Json(auth).into_response();
    }
    match respond(path, &body) {
        Some(reply) => Json(reply).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

pub fn spawn_openbao() -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind fake openbao");
    listener
        .set_nonblocking(true)
        .expect("nonblocking listener");
    let url = format!(
        "http://{}",
        listener.local_addr().expect("listener address")
    );
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("fake openbao runtime");
        runtime.block_on(async move {
            let listener = tokio::net::TcpListener::from_std(listener).expect("tokio listener");
            axum::serve(listener, Router::new().fallback(handle))
                .await
                .expect("fake openbao server");
        });
    });
    url
}

pub fn openbao_credentials() -> std::path::PathBuf {
    let directory = std::env::temp_dir().join(format!(
        "csfx-openbao-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&directory).expect("credentials directory");
    let pair = rcgen::generate_simple_self_signed(vec!["localhost".to_string()])
        .expect("client certificate");
    let certificate = pair.cert.pem();
    let files = [
        ("openbao-ca", certificate.clone()),
        ("openbao-client-certificate", certificate),
        ("openbao-client-key", pair.signing_key.serialize_pem()),
        ("openbao-role-id", "role".to_string()),
        ("openbao-secret-id", "secret".to_string()),
    ];
    for (name, content) in files {
        std::fs::write(directory.join(name), content).expect("credential file");
    }
    directory
}
