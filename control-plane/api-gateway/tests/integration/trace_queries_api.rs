use axum::http::{Method, StatusCode};
use serde_json::Value;
use uuid::Uuid;

use crate::common::{harness, Harness};
use crate::role_resource_scope_api::{scoped_role, token_with_role};
use crate::traces_api::{export, hosted_source, ingest, span, Source};

const PROTOBUF: &str = "application/x-protobuf";

async fn seeded(harness: &Harness, trace: u8) -> Source {
    let source = hosted_source(harness).await;
    let spans = vec![
        span(trace, 1, None, "/checkout", 400, 502),
        span(trace, 2, Some(1), "/charges", 300, 200),
        span(trace.wrapping_add(100), 1, None, "/checkout", 100, 200),
    ];
    assert_eq!(
        ingest(
            harness,
            &source,
            source.workload,
            PROTOBUF,
            export("shop", spans)
        )
        .await,
        StatusCode::NO_CONTENT
    );
    source
}

async fn get(harness: &Harness, token: &str, uri: &str) -> (StatusCode, Value) {
    harness.send(Method::GET, uri, Some(token), None).await
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn latency_groups_server_spans_by_route() {
    let harness = harness().await;
    let source = seeded(&harness, 11).await;
    let (status, body) = harness
        .get(&format!(
            "/api/telemetry/latency?resource_group_id={}",
            source.group
        ))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let checkout = body["endpoints"]
        .as_array()
        .unwrap()
        .iter()
        .find(|endpoint| endpoint["route"] == "/checkout")
        .unwrap();
    assert_eq!(checkout["requests"], 2);
    assert_eq!(checkout["errors"], 1);
    assert_eq!(checkout["method"], "GET");
    assert!(checkout["p99_ms"].as_f64().unwrap() > checkout["p50_ms"].as_f64().unwrap());
    assert_eq!(body["series"].as_array().unwrap().len(), 48);
    assert_eq!(body["services"], serde_json::json!(["shop"]));
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn traces_list_filters_and_open_with_their_spans() {
    let harness = harness().await;
    let source = seeded(&harness, 12).await;
    let base = format!("/api/telemetry/traces?resource_group_id={}", source.group);

    let (_, all) = harness.get(&base).await;
    assert_eq!(all["total"], 2);
    assert_eq!(all["error_count"], 1);
    let (_, failed) = harness.get(&format!("{base}&errors_only=true")).await;
    assert_eq!(failed["total"], 1);
    assert_eq!(failed["traces"][0]["status_code"], 502);
    assert_eq!(failed["traces"][0]["span_count"], 2);
    let (_, slow) = harness.get(&format!("{base}&min_duration_ms=200")).await;
    assert_eq!(slow["total"], 1);
    let (_, searched) = harness.get(&format!("{base}&q=charges")).await;
    assert_eq!(searched["total"], 1);

    let trace_id = failed["traces"][0]["trace_id"].as_str().unwrap();
    let (status, detail) = harness
        .get(&format!(
            "/api/telemetry/traces/{trace_id}?resource_group_id={}",
            source.group
        ))
        .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["spans"].as_array().unwrap().len(), 2);
    assert_eq!(detail["root_name"], "GET /checkout");
    assert_eq!(
        detail["spans"][1]["parent_span_id"],
        detail["spans"][0]["span_id"]
    );
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn restricted_roles_only_see_their_resource_groups() {
    let harness = harness().await;
    let visible = seeded(&harness, 13).await;
    let hidden = seeded(&harness, 14).await;
    let role = scoped_role(&harness, &["workloads.view"], Some(&[visible.group])).await;
    let token = token_with_role(&harness, &role).await;

    let (status, listed) = get(&harness, &token, "/api/telemetry/traces?limit=200").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(listed["total"], 2);
    let (status, _) = get(
        &harness,
        &token,
        &format!("/api/telemetry/latency?resource_group_id={}", hidden.group),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let hidden_trace = "0e".repeat(16);
    let (status, _) = get(
        &harness,
        &token,
        &format!("/api/telemetry/traces/{hidden_trace}"),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = get(
        &harness,
        &token,
        &format!("/api/telemetry/traces/{}", Uuid::new_v4().simple()),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = get(&harness, &token, "/api/telemetry/traces/not-a-trace").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let huge_offset = format!("/api/telemetry/traces?offset={}", u64::MAX);
    let (status, _) = get(&harness, &token, &huge_offset).await;
    assert_eq!(status, StatusCode::OK);

    let outsider = scoped_role(&harness, &["resource_groups.view"], None).await;
    let outsider_token = token_with_role(&harness, &outsider).await;
    let (status, _) = get(&harness, &outsider_token, "/api/telemetry/traces").await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}
