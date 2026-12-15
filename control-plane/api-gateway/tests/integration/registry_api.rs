use axum::http::{Method, StatusCode};
use serde_json::json;
use uuid::Uuid;

use crate::common::harness;
use crate::support_a::{insert_agent, insert_api_key, keyed};

const ADMIN_CASES: [(&str, &str, &str); 13] = [
    ("POST", "/agents/pre-register", "/admin/agents/pre-register"),
    ("GET", "/agents/pending", "/admin/agents/pending"),
    (
        "DELETE",
        "/agents/pending/{id}",
        "/admin/agents/pending/{id}",
    ),
    ("POST", "/bootstrap-tokens", "/admin/bootstrap-tokens"),
    ("GET", "/bootstrap-tokens", "/admin/bootstrap-tokens"),
    (
        "POST",
        "/bootstrap-tokens/{id}/revoke",
        "/admin/bootstrap-tokens/{id}/revoke",
    ),
    ("GET", "/tokens", "/admin/tokens"),
    ("GET", "/agents", "/admin/agents"),
    ("GET", "/agents/{id}", "/admin/agents/{id}"),
    ("DELETE", "/agents/{id}", "/admin/agents/{id}"),
    ("GET", "/statistics", "/admin/statistics"),
    ("POST", "/agents/{id}/revoke", "/admin/agents/{id}/revoke"),
    (
        "GET",
        "/agents/{id}/endpoint",
        "/admin/agents/{id}/endpoint",
    ),
];

const VIEWER_ALLOWED: [&str; 4] = [
    "/agents",
    "/agents/{id}",
    "/statistics",
    "/agents/{id}/endpoint",
];

const OPEN_CASES: [(&str, &str, &str); 3] = [
    ("POST", "/agents/register", "/agents/register"),
    (
        "POST",
        "/agents/{id}/certificate",
        "/agents/{id}/certificate",
    ),
    ("GET", "/pki/crl", "/pki/crl"),
];

const AGENT_CASES: [&str; 2] = ["/agents/{id}/heartbeat", "/agents/{id}/rotate-certificate"];

fn resolve(template: &str, id: Uuid) -> String {
    template.replace("{id}", &id.to_string())
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn admin_routes_require_authentication_and_forward() {
    let harness = harness().await;
    let id = Uuid::new_v4();

    for (method, path, backend) in ADMIN_CASES {
        let method: Method = method.parse().unwrap();
        let uri = format!("/api/registry/admin{}", resolve(path, id));
        let body = Some(json!({"name": "node", "hostname": "node.test"}));

        let (status, _) = harness.send(method.clone(), &uri, None, body.clone()).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{}", uri);

        let (status, echoed) = harness.admin(method.clone(), &uri, body).await;
        assert_eq!(status, StatusCode::OK, "{}", uri);
        assert_eq!(echoed["path"], resolve(backend, id), "{}", uri);
        assert_eq!(echoed["method"], method.as_str(), "{}", uri);
    }
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn admin_routes_reject_users_without_permission() {
    let harness = harness().await;
    let limited = harness.limited_token().await;
    let id = Uuid::new_v4();

    for (method, path, _) in ADMIN_CASES {
        let method: Method = method.parse().unwrap();
        let uri = format!("/api/registry/admin{}", resolve(path, id));
        let body = Some(json!({"name": "node", "hostname": "node.test"}));

        let (status, _) = harness.send(method, &uri, Some(&limited), body).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{}", uri);
    }
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn viewers_can_read_inventory_but_not_manage_the_registry() {
    let harness = harness().await;
    let viewer = harness.viewer_token().await;
    let id = Uuid::new_v4();

    for (method, path, _) in ADMIN_CASES {
        let method: Method = method.parse().unwrap();
        let uri = format!("/api/registry/admin{}", resolve(path, id));
        let body = Some(json!({"name": "node", "hostname": "node.test"}));
        let expected = if method == Method::GET && VIEWER_ALLOWED.contains(&path) {
            StatusCode::OK
        } else {
            StatusCode::FORBIDDEN
        };

        let (status, _) = harness.send(method, &uri, Some(&viewer), body).await;
        assert_eq!(status, expected, "{}", uri);
    }
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn viewers_cannot_change_event_state() {
    let harness = harness().await;
    let viewer = harness.viewer_token().await;
    let id = Uuid::new_v4();

    for (method, uri) in [
        (Method::POST, format!("/api/events/{id}/resolve")),
        (Method::POST, format!("/api/agents/{id}/maintenance")),
        (Method::DELETE, format!("/api/agents/{id}/maintenance")),
    ] {
        let (status, _) = harness
            .send(method, &uri, Some(&viewer), Some(json!({"until": null})))
            .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{}", uri);
    }
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn agent_routes_are_forwarded_without_a_user_session() {
    let harness = harness().await;
    let id = Uuid::new_v4();

    for (method, path, backend) in OPEN_CASES {
        let method: Method = method.parse().unwrap();
        let uri = format!("/api/registry{}", resolve(path, id));

        let (status, echoed) = harness
            .send(method.clone(), &uri, None, Some(json!({"csr_pem": "x"})))
            .await;

        assert_eq!(status, StatusCode::OK, "{}", uri);
        assert_eq!(echoed["path"], resolve(backend, id), "{}", uri);
    }
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn agent_routes_require_the_agent_key_for_its_own_id() {
    let harness = harness().await;
    let agent = insert_agent(&harness.db, "worker", "Online").await;
    let key = insert_api_key(&harness.db, agent.id).await;
    let body = Some(json!({"new_csr_pem": "x"}));

    for path in AGENT_CASES {
        let own = format!("/api/registry{}", resolve(path, agent.id));
        let foreign = format!("/api/registry{}", resolve(path, Uuid::new_v4()));

        let (status, _) = harness.send(Method::POST, &own, None, body.clone()).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{}", own);

        let (status, echoed) = keyed(&harness, Method::POST, &own, &key, body.clone()).await;
        assert_eq!(status, StatusCode::OK, "{}", own);
        assert_eq!(echoed["path"], resolve(path, agent.id), "{}", own);

        let (status, _) = keyed(&harness, Method::POST, &foreign, &key, body.clone()).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{}", foreign);
    }
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn registry_health_reports_backend_state() {
    let harness = harness().await;

    let (status, body) = harness
        .send(Method::GET, "/api/registry/health", None, None)
        .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "healthy");
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn internal_bootstrap_token_endpoint_does_not_exist() {
    let harness = harness().await;
    let uri = "/api/registry/internal/bootstrap-token";

    for peer in ["127.0.0.1:1", "192.168.5.5:1", "8.8.8.8:1"] {
        let (status, _) = harness.send_from(peer, Method::GET, uri, None, None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{}", peer);
    }
}
