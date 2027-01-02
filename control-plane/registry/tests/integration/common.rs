use std::net::SocketAddr;
use std::sync::{Arc, Once};

use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Method, Request, StatusCode};
use axum::Router;
use http_body_util::BodyExt;
use rcgen::{CertificateParams, KeyPair, PKCS_ECDSA_P256_SHA256};
use registry::server::{create_router, AppState};
use registry::services::{
    api_keys::ApiKeyManager,
    bootstrap_tokens::BootstrapTokenManager,
    mgmt_ipam::MgmtIpamService,
    pki::{CertificatePolicy, PkiService},
    registry::AgentRegistry,
    tokens::TokenManager,
};
use sea_orm::DatabaseConnection;
use serde_json::Value;
use shared::openbao::OpenBao;
use test_support::fake_pki;
use tower::ServiceExt;
use uuid::Uuid;

fn openbao() -> OpenBao {
    static ENVIRONMENT: Once = Once::new();
    ENVIRONMENT.call_once(|| {
        std::env::set_var("OPENBAO_ADDRS", fake_pki::spawn_openbao());
        std::env::set_var("CREDENTIALS_DIRECTORY", fake_pki::openbao_credentials());
    });
    OpenBao::from_environment().expect("fake openbao client")
}

pub fn pki_service(db: DatabaseConnection) -> PkiService {
    PkiService::new(
        db,
        openbao(),
        fake_pki::root_pem().to_string(),
        CertificatePolicy {
            ttl: "24h".to_string(),
            require_attestation: false,
        },
    )
}

pub fn app_state(db: DatabaseConnection) -> AppState {
    rustls::crypto::ring::default_provider()
        .install_default()
        .ok();
    AppState {
        token_manager: Arc::new(TokenManager::new(db.clone())),
        bootstrap_token_manager: Arc::new(BootstrapTokenManager::new(db.clone())),
        api_key_manager: Arc::new(ApiKeyManager::new(db.clone())),
        agent_registry: Arc::new(AgentRegistry::new(db.clone())),
        pki_service: Arc::new(pki_service(db.clone())),
        openbao: openbao(),
        mgmt_ipam: Arc::new(MgmtIpamService::new(vec!["http://127.0.0.1:1".to_string()])),
        db,
        scheduler_url: "http://127.0.0.1:1".to_string(),
        gateway_url: "http://127.0.0.1:1".to_string(),
        http_client: reqwest::Client::new(),
        etcd_endpoints: vec!["http://127.0.0.1:1".to_string()],
        etcd: Default::default(),
    }
}

pub fn with_etcd_ipam(mut state: AppState) -> AppState {
    state.mgmt_ipam = Arc::new(MgmtIpamService::new(shared::etcd::endpoints_from_env()));
    state
}

pub async fn router() -> Router {
    create_router(app_state(migrated_database().await))
}

pub fn csr_pem() -> String {
    csr_pem_for(&KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).unwrap())
}

pub fn csr_pem_for(key: &KeyPair) -> String {
    CertificateParams::new(vec!["agent.csfx.test".to_string()])
        .unwrap()
        .serialize_request(key)
        .unwrap()
        .pem()
        .unwrap()
}

pub async fn insert_agent(db: &DatabaseConnection) -> Uuid {
    insert_agent_with(db, "worker", None).await
}

pub async fn insert_agent_with(
    db: &DatabaseConnection,
    role: &str,
    machine_id: Option<String>,
) -> Uuid {
    let id = Uuid::new_v4();
    registry::db::agents::create(
        db,
        registry::db::agents::NewAgent {
            id,
            name: format!("agent-{}", id.simple()),
            hostname: format!("host-{}", id.simple()),
            registration: registry::db::agents::Registration {
                agent_version: "0.2.2".to_string(),
                os_type: "linux".to_string(),
                os_version: "6.1".to_string(),
                architecture: "x86_64".to_string(),
                zone: None,
                tags: None,
            },
            wg_tunnel_ip: Some("10.100.0.2".to_string()),
            role: role.to_string(),
            machine_id,
        },
    )
    .await
    .expect("agent must be inserted");
    id
}

pub fn service_token(caller: &str) -> String {
    unsafe { std::env::set_var("CSFX_INTERNAL_TOKEN", "test-service-token") };
    shared::internal_auth::development_token(caller).unwrap()
}

pub async fn send(
    app: &Router,
    method: Method,
    uri: &str,
    body: Option<Value>,
    headers: &[(&str, &str)],
    peer: SocketAddr,
) -> (StatusCode, Value) {
    let token = service_token(shared::internal_auth::API_GATEWAY);
    let mut signed = vec![("x-csfx-internal-token", token.as_str())];
    signed.extend_from_slice(headers);
    send_unsigned(app, method, uri, body, &signed, peer).await
}

pub async fn send_unsigned(
    app: &Router,
    method: Method,
    uri: &str,
    body: Option<Value>,
    headers: &[(&str, &str)],
    peer: SocketAddr,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let payload = body.map_or_else(Body::empty, |value| Body::from(value.to_string()));
    let mut request = builder
        .header("content-type", "application/json")
        .body(payload)
        .unwrap();
    request.extensions_mut().insert(ConnectInfo(peer));
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, json)
}

pub async fn call(
    app: &Router,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    send(
        app,
        method,
        uri,
        body,
        &[],
        "127.0.0.1:9000".parse().unwrap(),
    )
    .await
}

pub use test_support::migrated_database;
