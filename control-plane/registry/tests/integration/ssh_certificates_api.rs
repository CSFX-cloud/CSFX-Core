use axum::http::{Method, StatusCode};
use chrono::{Duration, Utc};
use serde_json::{json, Value};
use shared::ssh_certificate::{ApprovedRequest, APPROVAL_NAMESPACE};
use test_support::fake_fido::{registered_approver, Authenticator, TOUCHED, UNTOUCHED};
use uuid::Uuid;

use crate::common::{call, router, send_unsigned, service_token};

const URI: &str = "/internal/ssh-certificates";
const PUBLIC_KEY: &str =
    "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcH";

fn request(minutes: i64) -> ApprovedRequest {
    ApprovedRequest {
        id: Uuid::new_v4(),
        requester_id: Uuid::new_v4(),
        agent_id: Uuid::new_v4(),
        public_key: PUBLIC_KEY.to_string(),
        expires_at: Utc::now() + Duration::minutes(minutes),
        signature: String::new(),
    }
}

fn approved(request: ApprovedRequest, key: &Authenticator, flags: u8) -> ApprovedRequest {
    let signature = key.sign(APPROVAL_NAMESPACE, &request.statement(), flags);
    ApprovedRequest {
        signature,
        ..request
    }
}

async fn issue(request: &ApprovedRequest) -> (StatusCode, Value) {
    call(&router().await, Method::POST, URI, Some(json!(request))).await
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn a_certificate_needs_the_signature_of_a_registered_approver() {
    let approver = registered_approver();
    let signed = approved(request(5), approver, TOUCHED);
    let (status, issued) = issue(&signed).await;
    assert_eq!(status, StatusCode::OK, "{issued}");
    assert!(issued["certificate"]
        .as_str()
        .unwrap()
        .contains(&format!("principals=node-{}", signed.agent_id)));

    let other_node = ApprovedRequest {
        agent_id: Uuid::new_v4(),
        ..signed
    };
    for refused in [
        request(5),
        other_node,
        approved(request(5), approver, UNTOUCHED),
        approved(request(5), &Authenticator::ed25519(), TOUCHED),
    ] {
        assert_eq!(issue(&refused).await.0, StatusCode::FORBIDDEN);
    }
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn approvals_outside_the_window_or_for_unclean_keys_are_refused() {
    let approver = registered_approver();
    for minutes in [-1, 60] {
        let stale = approved(request(minutes), approver, TOUCHED);
        assert_eq!(issue(&stale).await.0, StatusCode::GONE);
    }
    let unclean = ApprovedRequest {
        public_key: format!("{PUBLIC_KEY}\nexpires=0"),
        ..request(5)
    };
    let unclean = approved(unclean, approver, TOUCHED);
    assert_eq!(issue(&unclean).await.0, StatusCode::BAD_REQUEST);
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn only_the_gateway_may_forward_approvals() {
    let token = service_token(shared::internal_auth::SCHEDULER);
    let signed = approved(request(5), registered_approver(), TOUCHED);
    let (status, _) = send_unsigned(
        &router().await,
        Method::POST,
        URI,
        Some(json!(signed)),
        &[("x-csfx-internal-token", token.as_str())],
        "127.0.0.1:9000".parse().unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}
