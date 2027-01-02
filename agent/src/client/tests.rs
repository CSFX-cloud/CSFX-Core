use super::*;
use axum::extract::Path;
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

async fn serve(app: Router) -> ApiClient {
    install_test_crypto_provider();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    ApiClient::new(url, "pub".to_string(), None, None)
        .unwrap()
        .with_api_key("k".to_string())
}

async fn failing_client() -> ApiClient {
    serve(Router::new().fallback(|| async { (StatusCode::INTERNAL_SERVER_ERROR, "nope") })).await
}

fn join_plan() -> serde_json::Value {
    json!({
        "etcd_member_id": 3, "etcd_name": "etcd1", "etcd_initial_cluster": "etcd1=http://x",
        "join_secret_id": "secret",
        "vip": {"address": "10.0.0.9", "prefix_length": 24, "router_id": 7}
    })
}

fn workload() -> serde_json::Value {
    json!({
        "id": "w1", "image": "nginx", "cpu_millicores": 500, "memory_bytes": 1024,
        "restart_policy": "always", "disk_bytes": 4096,
        "ports": [{"container_port": 80, "protocol": "tcp"}],
        "env_vars": {"A": "b"}
    })
}

fn gateway() -> Router {
    Router::new()
        .route("/api/setup/ca.crt", get(|| async { "PEM" }))
        .route(
            "/api/cluster/masters/join",
            post(|| async { Json(join_plan()) }),
        )
        .route(
            "/api/cluster/masters/vip",
            get(|| async {
                Json(json!({"address": "10.0.0.9", "prefix_length": 24, "router_id": 1}))
            }),
        )
        .route(
            "/api/cluster/masters/promote",
            post(|| async { StatusCode::OK }),
        )
        .route(
            "/api/resource-groups/{id}/members",
            get(|Path(id): Path<String>| async move {
                Json(json!([{"agent_id": id, "service_name": "web", "guest_ip": "10.0.0.3"}]))
            }),
        )
        .route(
            "/api/resource-groups/{id}/site-services",
            get(|| async { Json(json!([{"service_name": "s", "address": "10.0.0.4"}])) }),
        )
        .route(
            "/api/resource-groups/{id}/peers",
            get(|| async { Json(peers()) }),
        )
        .route("/api/agents/mesh-peers", get(|| async { Json(peers()) }))
        .route(
            "/api/resource-groups/{id}/gateways/{gateway}/config",
            get(|| async { Json(json!({"routes": []})) }),
        )
        .route(
            "/api/resource-groups/{id}/vpn-peers",
            get(|| async {
                Json(json!([{"client_public_key": "k", "client_tunnel_ip": "10.8.0.2"}]))
            }),
        )
        .route(
            "/api/resource-groups/{id}/site-peers",
            get(|| async {
                Json(json!([{"public_key": "k", "endpoint": null, "allowed_ips": "192.168.10.0/24,192.168.11.0/24"}]))
            }),
        )
        .route(
            "/api/resource-groups/agent/active-ids",
            get(|| async { Json(json!(["rg1", "rg2"])) }),
        )
        .route(
            "/api/agents/self/workloads",
            get(|| async { Json(json!([workload()])) }),
        )
        .route(
            "/api/agents/self/workloads/stats",
            post(|| async { StatusCode::OK }),
        )
        .route(
            "/api/agents/self/workloads/{id}/restart-ack",
            post(|| async { StatusCode::NO_CONTENT }),
        )
        .route("/api/agents/self/logs", post(|| async { StatusCode::OK }))
        .route(
            "/api/agents/self/volumes",
            get(|| async { Json(volumes()) }),
        )
}

fn peers() -> serde_json::Value {
    json!([{
        "agent_id": "a", "wg_public_key": "k",
        "wg_endpoint": "1.2.3.4:5", "wg_tunnel_ip": "10.9.0.2"
    }])
}

fn volumes() -> serde_json::Value {
    json!([
        {"id": "1", "pool": "p", "image_name": "i", "status": "in_use"},
        {"id": "2", "pool": "p", "image_name": "i", "status": "in_use"},
        {"id": "3", "pool": "p", "image_name": "i", "status": "available"}
    ])
}

#[tokio::test]
async fn cluster_ca_and_master_endpoints() {
    let client = serve(gateway()).await;
    assert_eq!(
        fetch_unverified_cluster_ca(client.gateway_url())
            .await
            .unwrap(),
        "PEM"
    );
    let plan = client.request_join_plan().await.unwrap();
    assert_eq!(plan.etcd_name, "etcd1");
    assert_eq!(plan.vip.unwrap().router_id, 7);
    let vip = client.fetch_cluster_vip().await.unwrap().unwrap();
    assert_eq!(vip.address, "10.0.0.9");
    assert!(client.promote_master().await.unwrap());
}

#[tokio::test]
async fn promotion_conflict_is_not_an_error() {
    let app = Router::new().route(
        "/api/cluster/masters/promote",
        post(|| async { StatusCode::CONFLICT }),
    );
    assert!(!serve(app).await.promote_master().await.unwrap());
}

#[tokio::test]
async fn resource_group_endpoints_parse_responses() {
    let client = serve(gateway()).await;
    let members = client.fetch_resource_group_members("rg").await.unwrap();
    assert_eq!(members[0].agent_id, "rg");
    let services = client
        .fetch_resource_group_site_services("rg")
        .await
        .unwrap();
    assert_eq!(services[0].address, "10.0.0.4");
    let peers = client.fetch_resource_group_peers("rg").await.unwrap();
    assert_eq!(peers[0].wg_endpoint, "1.2.3.4:5");
    assert_eq!(client.fetch_mesh_peers().await.unwrap().len(), 1);
    let config = client.fetch_gateway_config("rg", "gw", "wl").await.unwrap();
    assert!(config["routes"].is_array());
    let vpn = client.fetch_resource_group_vpn_peers("rg").await.unwrap();
    assert_eq!(vpn[0].client_tunnel_ip, "10.8.0.2");
    let sites = client.fetch_resource_group_site_peers("rg").await.unwrap();
    assert_eq!(sites[0].allowed_ips, "192.168.10.0/24,192.168.11.0/24");
    let ids = client.fetch_active_resource_group_ids().await.unwrap();
    assert_eq!(ids, vec!["rg1".to_string(), "rg2".to_string()]);
}

#[tokio::test]
async fn workload_and_volume_endpoints() {
    let client = serve(gateway()).await;
    let workloads = client.fetch_assigned_workloads().await.unwrap();
    assert_eq!(workloads[0].image, "nginx");
    assert!(!workloads[0].restart_requested);
    assert_eq!(workloads[0].env_vars.as_ref().unwrap()["A"], "b");
    let volumes = client.fetch_assigned_volumes().await.unwrap();
    assert_eq!(volumes.len(), 2);
    assert_eq!(volumes[0].id, "1");
    assert_eq!(volumes[1].id, "2");
    client.ack_workload_restart("w1").await.unwrap();
}

#[tokio::test]
async fn newer_control_plane_fields_and_enum_values_are_tolerated() {
    let mut extended = workload();
    extended["id"] = json!("w-extended");
    extended["new_field"] = json!({"nested": true});
    extended["ports"][0]["new_port_field"] = json!(1);
    let mut unknown_protocol = workload();
    unknown_protocol["id"] = json!("w-unknown-protocol");
    unknown_protocol["ports"] = json!([
        unknown_protocol["ports"][0].clone(),
        {"container_port": 9, "protocol": "sctp"}
    ]);
    let client = serve_workloads(json!([extended, unknown_protocol])).await;
    let workloads = client.fetch_assigned_workloads().await.unwrap();
    let ids: Vec<&str> = workloads.iter().map(|w| w.id.as_str()).collect();
    assert_eq!(ids, vec!["w-extended", "w-unknown-protocol"]);
    assert_eq!(workloads[1].ports.as_ref().map(Vec::len), Some(1));
}

#[tokio::test]
async fn unreadable_workloads_fail_the_assignment_instead_of_being_dropped() {
    let mut broken = workload();
    broken["id"] = json!("w-broken");
    broken["cpu_millicores"] = json!("many");
    let client = serve_workloads(json!([workload(), broken, 7])).await;
    let error = client.fetch_assigned_workloads().await.unwrap_err();
    assert!(
        error.to_string().contains("ids=w-broken,unknown"),
        "{error}"
    );
}

async fn serve_workloads(body: serde_json::Value) -> ApiClient {
    serve(Router::new().route(
        "/api/agents/self/workloads",
        get(move || {
            let body = body.clone();
            async move { Json(body) }
        }),
    ))
    .await
}

#[tokio::test]
async fn requests_carry_the_protocol_version() {
    let client = serve(Router::new().route(
        "/api/agents/self/workloads",
        get(|headers: HeaderMap| async move {
            match headers.get(PROTOCOL_HEADER) {
                Some(value) if value == "1" => (StatusCode::OK, Json(json!([workload()]))),
                _ => (StatusCode::UPGRADE_REQUIRED, Json(json!([]))),
            }
        }),
    ))
    .await;
    assert_eq!(client.fetch_assigned_workloads().await.unwrap().len(), 1);
}

#[tokio::test]
async fn push_endpoints_skip_empty_payloads() {
    let client = serve(gateway()).await;
    client.push_workload_stats(Vec::new()).await.unwrap();
    let stat = WorkloadStatsUpdate {
        workload_id: "w".to_string(),
        cpu_usage_percent: Some(1.0),
        memory_usage_bytes: None,
        network_rx_bytes: None,
        network_tx_bytes: None,
        volume_usage: Vec::new(),
    };
    client.push_workload_stats(vec![stat]).await.unwrap();
    let entry = JournalEntry {
        level: "ERROR".to_string(),
        unit: "u".to_string(),
        message: "m".to_string(),
        timestamp_micros: Some(1),
        occurrences: 1,
    };
    client.push_logs(&[entry]).await.unwrap();
}

#[tokio::test]
async fn every_endpoint_reports_server_errors() {
    let client = failing_client().await;
    assert!(fetch_unverified_cluster_ca(client.gateway_url())
        .await
        .is_err());
    assert!(client.request_join_plan().await.is_err());
    assert!(client.fetch_cluster_vip().await.is_err());
    assert!(client.promote_master().await.is_err());
    assert!(client.fetch_resource_group_members("r").await.is_err());
    assert!(client
        .fetch_resource_group_site_services("r")
        .await
        .is_err());
    assert!(client.fetch_resource_group_peers("r").await.is_err());
    assert!(client.fetch_gateway_config("r", "g", "w").await.is_err());
    assert!(client.fetch_mesh_peers().await.is_err());
    assert!(client.fetch_resource_group_vpn_peers("r").await.is_err());
    assert!(client.fetch_active_resource_group_ids().await.is_err());
    assert!(client.fetch_assigned_workloads().await.is_err());
    assert!(client.fetch_assigned_volumes().await.is_err());
    assert!(client.ack_workload_restart("w").await.is_err());
    assert!(client.push_logs(&[]).await.is_err());
    let stat = WorkloadStatsUpdate {
        workload_id: "w".to_string(),
        cpu_usage_percent: None,
        memory_usage_bytes: None,
        network_rx_bytes: None,
        network_tx_bytes: None,
        volume_usage: Vec::new(),
    };
    assert!(client.push_workload_stats(vec![stat]).await.is_err());
}

#[tokio::test]
async fn malformed_bodies_are_parse_errors() {
    let app = Router::new().fallback(|| async { "not json" });
    let client = serve(app).await;
    assert!(client.request_join_plan().await.is_err());
    assert!(client.fetch_mesh_peers().await.is_err());
}

#[tokio::test]
async fn registration_retries_after_rate_limiting() {
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    let app = Router::new().route(
        "/api/registry/agents/register",
        post(move || {
            let counter = counter.clone();
            async move {
                if counter.fetch_add(1, Ordering::SeqCst) == 0 {
                    return (
                        StatusCode::TOO_MANY_REQUESTS,
                        [("Retry-After", "0")],
                        String::new(),
                    )
                        .into_response();
                }
                Json(json!({
                    "agent_id": Uuid::nil(), "api_key": "secret",
                    "certificate_pem": "cert", "ca_cert_pem": "ca", "wg_tunnel_ip": "10.9.0.5"
                }))
                .into_response()
            }
        }),
    );
    let client = serve(app).await;
    let response = client.register(&registration(Some("mid"))).await.unwrap();
    assert_eq!(response.api_key, "secret");
    assert_eq!(response.wg_tunnel_ip.as_deref(), Some("10.9.0.5"));
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

fn registration(machine_id: Option<&str>) -> RegisterRequest {
    RegisterRequest {
        registration_token: "t".to_string(),
        name: "n".to_string(),
        hostname: "h".to_string(),
        os_type: "linux".to_string(),
        os_version: "1".to_string(),
        architecture: "x86_64".to_string(),
        agent_version: "0.0.0".to_string(),
        tags: None,
        csr_pem: Some("csr".to_string()),
        machine_id: machine_id.map(str::to_string),
        attestation: None,
    }
}

#[tokio::test]
async fn registration_failures_include_the_body() {
    let client =
        serve(Router::new().fallback(|| async { (StatusCode::FORBIDDEN, "denied") })).await;
    let error = client
        .register(&registration(None))
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("403"));
    assert!(error.contains("denied"));
}

#[tokio::test]
async fn heartbeat_carries_identity_metrics_and_certificate() {
    let seen = Arc::new(std::sync::Mutex::new(None));
    let sink = seen.clone();
    let app = Router::new().route(
        "/api/registry/agents/{id}/heartbeat",
        post(
            move |headers: HeaderMap, Json(body): Json<serde_json::Value>| {
                let sink = sink.clone();
                async move {
                    *sink.lock().unwrap() = Some((headers, body));
                    Json(json!({
                        "worker_releases": {"x86_64-linux": {"manifest": "m", "signature": "s"}},
                        "ssh_enabled": true, "gateway_url": "https://gw"
                    }))
                }
            },
        ),
    );
    let client = serve(app).await;
    let statuses = vec![ContainerStatus {
        workload_id: "w".to_string(),
        container_id: "c".to_string(),
        status: "running".to_string(),
        reason: None,
    }];
    let response = client
        .heartbeat(
            Uuid::new_v4(),
            Some(statuses),
            Some(crate::system::LiveMetricsCollector::new().sample()),
        )
        .await
        .unwrap();
    assert!(response.ssh_enabled);
    assert_eq!(response.worker_releases["x86_64-linux"].manifest, "m");
    assert_eq!(response.gateway_url.as_deref(), Some("https://gw"));

    let (headers, body) = seen.lock().unwrap().take().unwrap();
    assert_eq!(headers["x-api-key"], "k");
    assert_eq!(body["wg_public_key"], "pub");
    assert!(body.get("wg_tunnel_ip").is_none());
    assert_eq!(body["container_statuses"][0]["workload_id"], "w");
    assert!(body["cpu_cores"].is_number());
}

#[tokio::test]
async fn heartbeat_without_metrics_and_failure() {
    let app = Router::new().route(
        "/api/registry/agents/{id}/heartbeat",
        post(|| async { Json(json!({})) }),
    );
    let ok = serve(app)
        .await
        .heartbeat(Uuid::nil(), None, None)
        .await
        .unwrap();
    assert!(ok.worker_releases.is_empty());
    assert!(!ok.ssh_enabled);
    let failed = failing_client()
        .await
        .heartbeat(Uuid::nil(), None, None)
        .await;
    assert!(failed.is_err());
}

#[test]
fn http_client_validates_the_cluster_ca() {
    install_test_crypto_provider();
    assert!(build_http_client(None).is_ok());
    let key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
    let cert = rcgen::CertificateParams::default()
        .self_signed(&key)
        .unwrap();
    assert!(build_http_client(Some(&cert.pem())).is_ok());
}

fn serve_self_signed(responses: usize) -> String {
    install_test_crypto_provider();
    let signed = rcgen::generate_simple_self_signed(vec!["127.0.0.1".to_string()]).unwrap();
    let key =
        rustls::pki_types::PrivateKeyDer::try_from(signed.signing_key.serialize_der()).unwrap();
    let config = Arc::new(
        rustls::ServerConfig::builder()
            .with_no_client_auth()
            .with_single_cert(vec![signed.cert.der().clone()], key)
            .unwrap(),
    );
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("https://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for _ in 0..responses {
            let (socket, _) = listener.accept().unwrap();
            let connection = rustls::ServerConnection::new(config.clone()).unwrap();
            let mut stream = rustls::StreamOwned::new(connection, socket);
            let mut request = [0u8; 1024];
            if std::io::Read::read(&mut stream, &mut request).is_ok() {
                let reply = b"HTTP/1.1 200 OK\r\ncontent-length: 3\r\nconnection: close\r\n\r\nPEM";
                std::io::Write::write_all(&mut stream, reply).unwrap();
            }
        }
    });
    url
}

#[tokio::test]
async fn only_the_cluster_ca_download_accepts_an_unknown_certificate() {
    let url = serve_self_signed(2);
    let refused = build_http_client(None).unwrap().get(&url).send().await;
    assert!(refused.unwrap_err().is_connect());
    assert_eq!(fetch_unverified_cluster_ca(&url).await.unwrap(), "PEM");
}

#[tokio::test]
async fn registry_tokens_are_requested_per_repository() {
    let client = serve(Router::new().route(
        "/api/agents/self/registry-token",
        post(
            |headers: HeaderMap, Json(body): Json<serde_json::Value>| async move {
                assert_eq!(headers["X-API-Key"], "k");
                Json(json!({ "token": format!("for {}", body["repository"].as_str().unwrap()) }))
            },
        ),
    ))
    .await;
    let token = client.fetch_registry_token("rg-1/main/app").await.unwrap();
    assert_eq!(token, "for rg-1/main/app");
    let refused = failing_client().await.fetch_registry_token("x").await;
    assert!(refused.is_err());
}
