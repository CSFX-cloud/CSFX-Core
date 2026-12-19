use axum::http::{Method, StatusCode};
use opentelemetry_proto::tonic::collector::trace::v1::ExportTraceServiceRequest;
use opentelemetry_proto::tonic::common::v1::{any_value::Value as AnyKind, AnyValue, KeyValue};
use opentelemetry_proto::tonic::resource::v1::Resource;
use opentelemetry_proto::tonic::trace::v1::{span::SpanKind, ResourceSpans, ScopeSpans, Span};
use prost::Message;
use sea_orm::{ConnectionTrait, DbBackend, Statement};
use uuid::Uuid;

use crate::common::{harness, Harness};
use crate::support_a::{
    insert_agent, insert_api_key, insert_group, insert_workload, raw, WorkloadSpec,
};

const PROTOBUF: &str = "application/x-protobuf";

pub struct Source {
    pub group: Uuid,
    pub workload: Uuid,
    pub key: String,
}

pub async fn hosted_source(harness: &Harness) -> Source {
    let group = insert_group(&harness.db, harness.org_id).await;
    let agent = insert_agent(&harness.db, "worker", "Online").await;
    let key = insert_api_key(&harness.db, agent.id).await;
    let workload = insert_workload(
        &harness.db,
        WorkloadSpec::new(group.id, Some(agent.id), "running"),
    )
    .await;
    Source {
        group: group.id,
        workload: workload.id,
        key,
    }
}

fn attribute(key: &str, value: AnyKind) -> KeyValue {
    KeyValue {
        key: key.to_string(),
        value: Some(AnyValue { value: Some(value) }),
        ..Default::default()
    }
}

pub fn span(
    trace: u8,
    span: u8,
    parent: Option<u8>,
    route: &str,
    millis: u64,
    status: i64,
) -> Span {
    let start = (chrono::Utc::now().timestamp_nanos_opt().unwrap() as u64) - 60_000_000_000;
    Span {
        trace_id: vec![trace; 16],
        span_id: vec![span; 8],
        parent_span_id: parent.map(|id| vec![id; 8]).unwrap_or_default(),
        name: format!("GET {route}"),
        kind: SpanKind::Server as i32,
        start_time_unix_nano: start,
        end_time_unix_nano: start + millis * 1_000_000,
        attributes: vec![
            attribute("http.request.method", AnyKind::StringValue("GET".into())),
            attribute("http.route", AnyKind::StringValue(route.into())),
            attribute("http.response.status_code", AnyKind::IntValue(status)),
        ],
        ..Default::default()
    }
}

pub fn export(service: &str, spans: Vec<Span>) -> Vec<u8> {
    ExportTraceServiceRequest {
        resource_spans: vec![ResourceSpans {
            resource: Some(Resource {
                attributes: vec![attribute(
                    "service.name",
                    AnyKind::StringValue(service.into()),
                )],
                ..Default::default()
            }),
            scope_spans: vec![ScopeSpans {
                spans,
                ..Default::default()
            }],
            ..Default::default()
        }],
    }
    .encode_to_vec()
}

pub async fn ingest(
    harness: &Harness,
    source: &Source,
    workload: Uuid,
    content_type: &str,
    body: Vec<u8>,
) -> StatusCode {
    let uri = format!(
        "/api/resource-groups/{}/traces?source_workload_id={workload}",
        source.group
    );
    raw(
        harness,
        Method::POST,
        &uri,
        &[("x-api-key", &source.key), ("content-type", content_type)],
        body,
    )
    .await
    .0
}

async fn stored(harness: &Harness, group: Uuid) -> i64 {
    let sql = format!("SELECT COUNT(*) FROM trace_spans WHERE resource_group_id = '{group}'");
    harness
        .db
        .query_one(Statement::from_string(DbBackend::Postgres, sql))
        .await
        .unwrap()
        .unwrap()
        .try_get_by_index(0)
        .unwrap()
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn hosting_agent_stores_spans_once() {
    let harness = harness().await;
    let source = hosted_source(&harness).await;
    let body = export(
        "orders",
        vec![
            span(1, 1, None, "/orders", 40, 200),
            span(1, 2, Some(1), "/orders", 10, 200),
        ],
    );

    assert_eq!(
        ingest(&harness, &source, source.workload, PROTOBUF, body.clone()).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        ingest(&harness, &source, source.workload, PROTOBUF, body).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(stored(&harness, source.group).await, 2);
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn exports_for_foreign_workloads_are_refused() {
    let harness = harness().await;
    let source = hosted_source(&harness).await;
    let other = hosted_source(&harness).await;
    let body = export("orders", vec![span(2, 1, None, "/orders", 40, 200)]);

    assert_eq!(
        ingest(&harness, &source, other.workload, PROTOBUF, body.clone()).await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        ingest(&harness, &source, Uuid::new_v4(), PROTOBUF, body).await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(stored(&harness, source.group).await, 0);
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn malformed_or_json_exports_are_rejected() {
    let harness = harness().await;
    let source = hosted_source(&harness).await;

    assert_eq!(
        ingest(
            &harness,
            &source,
            source.workload,
            "application/json",
            b"{}".to_vec()
        )
        .await,
        StatusCode::UNSUPPORTED_MEDIA_TYPE
    );
    assert_eq!(
        ingest(
            &harness,
            &source,
            source.workload,
            PROTOBUF,
            vec![0xff, 0xff, 0xff]
        )
        .await,
        StatusCode::BAD_REQUEST
    );
    let anonymous = format!(
        "/api/resource-groups/{}/traces?source_workload_id={}",
        source.group, source.workload
    );
    let (status, _, _) = raw(
        &harness,
        Method::POST,
        &anonymous,
        &[("content-type", PROTOBUF)],
        vec![],
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn secrets_never_reach_the_database() {
    let harness = harness().await;
    let source = hosted_source(&harness).await;
    let mut leaky = span(3, 1, None, "/login", 20, 200);
    leaky.name = "GET /login?password=hunter2".to_string();
    leaky.attributes.extend([
        attribute(
            "http.request.header.authorization",
            AnyKind::StringValue("Bearer abcdefghijklmnop".into()),
        ),
        attribute(
            "db.statement",
            AnyKind::StringValue("SELECT * FROM users WHERE email = 'jane@example.com'".into()),
        ),
        attribute(
            "client.address",
            AnyKind::StringValue("203.0.113.57".into()),
        ),
    ]);
    assert_eq!(
        ingest(
            &harness,
            &source,
            source.workload,
            PROTOBUF,
            export("auth", vec![leaky])
        )
        .await,
        StatusCode::NO_CONTENT
    );

    let sql = format!("SELECT name || ' ' || attributes::text AS stored FROM trace_spans WHERE resource_group_id = '{}'", source.group);
    let stored: String = harness
        .db
        .query_one(Statement::from_string(DbBackend::Postgres, sql))
        .await
        .unwrap()
        .unwrap()
        .try_get("", "stored")
        .unwrap();
    for secret in [
        "hunter2",
        "abcdefghijklmnop",
        "jane@example.com",
        "203.0.113.57",
    ] {
        assert!(!stored.contains(secret), "{secret} leaked into {stored}");
    }
    assert!(stored.contains("GET /login?password=***"));
    assert!(stored.contains("203.0.113.0"));
}
