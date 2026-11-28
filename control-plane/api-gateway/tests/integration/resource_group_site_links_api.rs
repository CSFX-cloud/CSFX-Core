use axum::http::{Method, StatusCode};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use serde_json::{json, Value};

use crate::common::{harness, Harness};
use crate::support_a::{
    insert_agent, insert_api_key, insert_group, insert_workload, keyed, raw, WorkloadSpec,
};

fn public_key(seed: u8) -> String {
    B64.encode([seed; 32])
}

async fn create_link(harness: &Harness, group: uuid::Uuid, body: Value) -> (StatusCode, Value) {
    harness
        .post(&format!("/api/resource-groups/{group}/site-links"), body)
        .await
}

fn link(name: &str, seed: u8, cidrs: &[&str]) -> Value {
    json!({
        "name": name,
        "remote_public_key": public_key(seed),
        "remote_endpoint": "203.0.113.7:51820",
        "remote_cidrs": cidrs,
    })
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn site_links_are_created_listed_and_deleted() {
    let harness = harness().await;
    let group = insert_group(&harness.db, harness.org_id).await;

    let (status, created) =
        create_link(&harness, group.id, link("office", 1, &["192.168.77.0/24"])).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["remote_cidrs"], json!(["192.168.77.0/24"]));

    let base = format!("/api/resource-groups/{}/site-links", group.id);
    let (_, listed) = harness.get(&base).await;
    assert_eq!(listed.as_array().unwrap().len(), 1);

    let uri = format!("{base}/{}", created["id"].as_str().unwrap());
    assert_eq!(
        harness.admin(Method::DELETE, &uri, None).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        harness.admin(Method::DELETE, &uri, None).await.0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn site_links_reject_invalid_and_overlapping_input() {
    let harness = harness().await;
    let group = insert_group(&harness.db, harness.org_id).await;

    let mut bad_key = link("bad-key", 2, &["192.168.78.0/24"]);
    bad_key["remote_public_key"] = json!("not-a-key");
    let mut bad_endpoint = link("bad-endpoint", 3, &["192.168.79.0/24"]);
    bad_endpoint["remote_endpoint"] = json!("no-port");
    for (body, expected) in [
        (bad_key, StatusCode::BAD_REQUEST),
        (bad_endpoint, StatusCode::BAD_REQUEST),
        (
            link("Bad Name", 4, &["192.168.80.0/24"]),
            StatusCode::BAD_REQUEST,
        ),
        (link("public", 5, &["8.8.8.0/24"]), StatusCode::BAD_REQUEST),
        (link("empty", 6, &[]), StatusCode::BAD_REQUEST),
        (
            link("inside", 7, &[group.internal_cidr.as_str()]),
            StatusCode::CONFLICT,
        ),
        (link("mgmt", 8, &["10.100.0.0/24"]), StatusCode::CONFLICT),
    ] {
        let (status, body) = create_link(&harness, group.id, body).await;
        assert_eq!(status, expected, "{body}");
    }

    let (status, _) = create_link(&harness, group.id, link("first", 9, &["192.168.81.0/24"])).await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, _) =
        create_link(&harness, group.id, link("second", 10, &["192.168.81.0/25"])).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (status, _) =
        create_link(&harness, group.id, link("first", 11, &["192.168.82.0/24"])).await;
    assert_eq!(status, StatusCode::CONFLICT);
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn only_the_gateway_agent_receives_site_peers() {
    let harness = harness().await;
    let group = insert_group(&harness.db, harness.org_id).await;
    let gateway = insert_agent(&harness.db, "worker", "Online").await;
    let other = insert_agent(&harness.db, "worker", "Online").await;
    let gateway_key = insert_api_key(&harness.db, gateway.id).await;
    let other_key = insert_api_key(&harness.db, other.id).await;
    insert_workload(
        &harness.db,
        WorkloadSpec::new(group.id, Some(gateway.id), "running"),
    )
    .await;
    insert_workload(
        &harness.db,
        WorkloadSpec::new(group.id, Some(other.id), "running"),
    )
    .await;
    create_link(
        &harness,
        group.id,
        link("office", 12, &["192.168.83.0/24", "192.168.84.0/24"]),
    )
    .await;

    let uri = format!("/api/resource-groups/{}/site-peers", group.id);
    let (status, peers) = keyed(&harness, Method::GET, &uri, &gateway_key, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(peers[0]["public_key"], public_key(12));
    assert_eq!(peers[0]["allowed_ips"], "192.168.83.0/24,192.168.84.0/24");
    let (_, none) = keyed(&harness, Method::GET, &uri, &other_key, None).await;
    assert!(none.as_array().unwrap().is_empty());
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn the_remote_config_points_at_the_gateway_and_the_group_range() {
    let harness = harness().await;
    let group = insert_group(&harness.db, harness.org_id).await;
    let (_, created) =
        create_link(&harness, group.id, link("office", 13, &["192.168.85.0/24"])).await;
    let uri = format!(
        "/api/resource-groups/{}/site-links/{}/config",
        group.id,
        created["id"].as_str().unwrap()
    );
    let auth = format!("Bearer {}", harness.token);
    let (status, _, _) = raw(
        &harness,
        Method::GET,
        &uri,
        &[("authorization", &auth)],
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);

    let agent = insert_agent(&harness.db, "worker", "Online").await;
    insert_workload(
        &harness.db,
        WorkloadSpec::new(group.id, Some(agent.id), "running"),
    )
    .await;
    let (status, _, bytes) = raw(
        &harness,
        Method::GET,
        &uri,
        &[("authorization", &auth)],
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let config = String::from_utf8(bytes.to_vec()).unwrap();
    assert!(config.contains(&format!("AllowedIPs = {}", group.internal_cidr)));
    assert!(config.contains("PersistentKeepalive = 25"));
}
