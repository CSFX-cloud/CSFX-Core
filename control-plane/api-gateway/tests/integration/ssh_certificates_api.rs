use api_gateway::prune::prune_ssh_requests;
use axum::http::{Method, StatusCode};
use chrono::{Duration, Utc};
use entity::{ssh_certificate_requests, SshCertificateRequests};
use sea_orm::sea_query::Expr;
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::common::{Harness, SSH_SETTING_LOCK};
use crate::support_a::{insert_agent, scripted_full, REFUSED_SIGNATURE};

const URI: &str = "/api/ssh/certificates";
const SIGNATURE: &str = "scripted-signature";
const SOFTWARE_KEY: &str =
    "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcH me@laptop";
const HARDWARE_KEY: &str = "sk-ssh-ed25519@openssh.com AAAAGnNrLXNzaC1lZDI1NTE5QG9wZW5zc2guY29tAAAAIAcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHAAAABHNzaDo= me@yubikey";
const DISGUISED_KEY: &str = "sk-ssh-ed25519@openssh.com AAAAC3NzaC1lZDI1NTE5AAAAIAcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcH me@laptop";

fn body(agent_id: Uuid, public_key: &str) -> Value {
    json!({"agent_id": agent_id, "public_key": public_key})
}

async fn set_ssh(harness: &Harness, enabled: bool) {
    let access = json!({"enabled": enabled, "duration_hours": 1});
    let (status, _) = harness
        .admin(Method::PUT, "/api/admin/settings/ssh", Some(access))
        .await;
    assert_eq!(status, StatusCode::OK);
}

async fn rejected_requests(harness: &Harness, agent_id: Uuid) {
    for (key, expected) in [
        ("ssh-rsa AAAAB3NzaC1yc2E", StatusCode::BAD_REQUEST),
        ("not a key", StatusCode::BAD_REQUEST),
    ] {
        assert_eq!(harness.post(URI, body(agent_id, key)).await.0, expected);
    }
    let unknown = body(Uuid::new_v4(), SOFTWARE_KEY);
    assert_eq!(harness.post(URI, unknown).await.0, StatusCode::NOT_FOUND);
    let limited = harness.limited_token().await;
    let denied = harness
        .send(
            Method::POST,
            URI,
            Some(&limited),
            Some(body(agent_id, SOFTWARE_KEY)),
        )
        .await;
    assert_eq!(denied.0, StatusCode::FORBIDDEN);
}

async fn approve(
    harness: &Harness,
    uri: &str,
    token: &str,
    signature: &str,
) -> (StatusCode, Value) {
    let approval = json!({"signature": signature});
    harness
        .send(Method::POST, uri, Some(token), Some(approval))
        .await
}

async fn issued_only_with_an_approval(harness: &Harness, agent_id: Uuid) {
    let (status, pending) = harness.post(URI, body(agent_id, SOFTWARE_KEY)).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert_eq!(pending["status"], "pending");
    assert_eq!(pending["certificate"], Value::Null);
    let request = format!("{URI}/{}", pending["id"].as_str().unwrap());
    let uri = format!("{request}/approve");
    let refused = harness
        .post(&uri, json!({"signature": REFUSED_SIGNATURE}))
        .await;
    assert_eq!(refused.0, StatusCode::FORBIDDEN);
    assert_eq!(harness.get(&request).await.1["status"], "pending");
    let (status, issued) = harness.post(&uri, json!({"signature": SIGNATURE})).await;
    assert_eq!(status, StatusCode::OK, "{issued}");
    assert_eq!(issued["principal"], format!("node-{agent_id}"));
    let certificate = issued["certificate"].as_str().unwrap();
    assert!(certificate.contains(&format!("principals=node-{agent_id}")));
}

async fn hardware_key_enforced(harness: &Harness, agent_id: Uuid) {
    std::env::set_var("CSFX_SSH_HARDWARE_KEY_REQUIRED", "1");
    let software = harness.post(URI, body(agent_id, SOFTWARE_KEY)).await;
    let disguised = harness.post(URI, body(agent_id, DISGUISED_KEY)).await;
    let hardware = harness.post(URI, body(agent_id, HARDWARE_KEY)).await;
    std::env::remove_var("CSFX_SSH_HARDWARE_KEY_REQUIRED");
    assert_eq!(software.0, StatusCode::BAD_REQUEST);
    assert_eq!(disguised.0, StatusCode::BAD_REQUEST);
    assert_eq!(hardware.0, StatusCode::ACCEPTED);
}

async fn approval_flow(harness: &Harness, agent_id: Uuid) {
    let (status, pending) = harness.post(URI, body(agent_id, SOFTWARE_KEY)).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert_eq!(pending["status"], "pending");
    assert_eq!(pending["certificate"], Value::Null);
    let request = format!("{URI}/{}", pending["id"].as_str().unwrap());
    let approval = format!("{request}/approve");
    let listed = pending_entry(harness, &pending["id"]).await.unwrap();
    assert!(listed["node"].is_string());
    assert!(listed["requester"].is_string());
    assert_eq!(listed["principal"], format!("node-{agent_id}"));

    let own = harness
        .post(&approval, json!({"signature": SIGNATURE}))
        .await;
    assert_eq!(own.0, StatusCode::FORBIDDEN);
    let (_, _, approver) = harness.user_with_token().await;
    let foreign = harness
        .send(Method::GET, &request, Some(&approver), None)
        .await;
    assert_eq!(foreign.0, StatusCode::OK);
    assert_eq!(foreign.1["status"], "pending");
    assert_eq!(foreign.1["principal"], format!("node-{agent_id}"));
    assert!(foreign.1["public_key"]
        .as_str()
        .unwrap()
        .starts_with("ssh-ed25519 "));

    let (status, approved) = approve(harness, &approval, &approver, SIGNATURE).await;
    assert_eq!(status, StatusCode::OK, "{approved}");
    assert_eq!(approved["status"], "issued");
    assert_eq!(approved["certificate"], Value::Null);
    let (_, fetched) = harness.get(&request).await;
    assert_eq!(fetched["status"], "issued");
    assert!(fetched["certificate"].is_string());
    let (_, seen_by_approver) = harness
        .send(Method::GET, &request, Some(&approver), None)
        .await;
    assert_eq!(seen_by_approver["certificate"], Value::Null);
    assert!(pending_entry(harness, &pending["id"]).await.is_none());
    let again = approve(harness, &approval, &approver, SIGNATURE).await;
    assert_eq!(again.0, StatusCode::CONFLICT);
}

async fn pending_entry(harness: &Harness, id: &Value) -> Option<Value> {
    let (status, listed) = harness.get(URI).await;
    assert_eq!(status, StatusCode::OK);
    listed
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| &entry["id"] == id)
        .cloned()
}

async fn old_requests_are_pruned(harness: &Harness, agent_id: Uuid) {
    let (_, old) = harness.post(URI, body(agent_id, SOFTWARE_KEY)).await;
    let (_, fresh) = harness.post(URI, body(agent_id, SOFTWARE_KEY)).await;
    let old_id = Uuid::parse_str(old["id"].as_str().unwrap()).unwrap();
    let fresh_id = Uuid::parse_str(fresh["id"].as_str().unwrap()).unwrap();
    SshCertificateRequests::update_many()
        .col_expr(
            ssh_certificate_requests::Column::CreatedAt,
            Expr::value((Utc::now() - Duration::days(2)).naive_utc()),
        )
        .filter(ssh_certificate_requests::Column::Id.eq(old_id))
        .exec(&harness.db)
        .await
        .unwrap();
    prune_ssh_requests(&harness.db, Utc::now() - Duration::days(1))
        .await
        .unwrap();
    let remaining = |id| SshCertificateRequests::find_by_id(id).one(&harness.db);
    assert!(remaining(old_id).await.unwrap().is_none());
    assert!(remaining(fresh_id).await.unwrap().is_some());
}

async fn expired_request_is_refused(harness: &Harness, agent_id: Uuid) {
    let (_, pending) = harness.post(URI, body(agent_id, SOFTWARE_KEY)).await;
    let id = Uuid::parse_str(pending["id"].as_str().unwrap()).unwrap();
    SshCertificateRequests::update_many()
        .col_expr(
            ssh_certificate_requests::Column::ExpiresAt,
            Expr::value((Utc::now() - Duration::minutes(1)).naive_utc()),
        )
        .filter(ssh_certificate_requests::Column::Id.eq(id))
        .exec(&harness.db)
        .await
        .unwrap();
    let (_, _, approver) = harness.user_with_token().await;
    let approval = format!("{URI}/{id}/approve");
    let expired = approve(harness, &approval, &approver, SIGNATURE).await;
    assert_eq!(expired.0, StatusCode::GONE);
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn ssh_certificates_are_bound_to_a_node_and_need_open_access() {
    let _setting = SSH_SETTING_LOCK.lock().await;
    let (harness, _state) = scripted_full().await;
    let agent_id = insert_agent(&harness.db, "worker", "online").await.id;
    set_ssh(&harness, false).await;
    let closed = harness.post(URI, body(agent_id, SOFTWARE_KEY)).await;
    assert_eq!(closed.0, StatusCode::CONFLICT);
    set_ssh(&harness, true).await;
    rejected_requests(&harness, agent_id).await;
    issued_only_with_an_approval(&harness, agent_id).await;
    hardware_key_enforced(&harness, agent_id).await;

    std::env::set_var("CSFX_SSH_APPROVAL_REQUIRED", "1");
    approval_flow(&harness, agent_id).await;
    expired_request_is_refused(&harness, agent_id).await;
    old_requests_are_pruned(&harness, agent_id).await;
    std::env::remove_var("CSFX_SSH_APPROVAL_REQUIRED");
    set_ssh(&harness, false).await;
}
