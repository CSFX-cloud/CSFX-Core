use axum::http::{Method, StatusCode};
use entity::entities::resource_groups;
use entity::ManagedServices;
use sea_orm::EntityTrait;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::common::{harness, Harness};
use crate::support_a::insert_group;

fn database(name: &str) -> Value {
    json!({
        "name": name,
        "version": "17",
        "tier": "ha",
        "cpu_millicores": 1000,
        "memory_bytes": 2147483648u64,
        "disk_gb": 20,
    })
}

async fn setup() -> (Harness, resource_groups::Model, String) {
    std::env::set_var("CSFX_POSTGRES_IMAGES", "17=registry.internal/postgres:17");
    let harness = harness().await;
    let group = insert_group(&harness.db, harness.org_id).await;
    let base = format!("/api/resource-groups/{}/databases", group.id);
    (harness, group, base)
}

async fn remove_group(harness: &Harness, id: Uuid) {
    resource_groups::Entity::delete_by_id(id)
        .exec(&harness.db)
        .await
        .unwrap();
}

async fn send(harness: &Harness, method: Method, uri: &str, body: Option<Value>) -> StatusCode {
    harness
        .send(method, uri, Some(&harness.token), body)
        .await
        .0
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn databases_are_created_with_defaults_scaled_and_archived() {
    let (harness, group, base) = setup().await;
    let limited = harness.limited_token().await;
    let (status, _) = harness
        .send(
            Method::POST,
            &base,
            Some(&limited),
            Some(database("orders")),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, created) = harness.post(&base, database("orders")).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["replicas"], 2);
    assert_eq!(created["backup_retention_days"], 7);
    let item = format!("{base}/{}", created["id"].as_str().unwrap());

    let patch = |body: Value| send(&harness, Method::PATCH, &item, Some(body));
    assert_eq!(
        patch(json!({ "disk_gb": 10 })).await,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        patch(json!({ "replicas": 0 })).await,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        patch(json!({ "replicas": 3, "disk_gb": 40 })).await,
        StatusCode::OK
    );

    let keep = format!("{item}?keep_backups_days=30");
    assert_eq!(
        send(&harness, Method::DELETE, &keep, None).await,
        StatusCode::ACCEPTED
    );
    assert_eq!(patch(json!({ "replicas": 4 })).await, StatusCode::CONFLICT);
    assert_eq!(
        send(&harness, Method::DELETE, &item, None).await,
        StatusCode::ACCEPTED
    );
    let (_, listed) = harness.get(&base).await;
    assert_eq!(listed[0]["status"], "deleting");
    remove_group(&harness, group.id).await;
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn unreachable_databases_answer_unavailable_and_stay_scoped_to_their_group() {
    let (harness, group, base) = setup().await;
    let other = insert_group(&harness.db, harness.org_id).await;
    let (_, created) = harness.post(&base, database("scoped")).await;
    let id: Uuid = created["id"].as_str().unwrap().parse().unwrap();

    let (status, _) = harness.get(&format!("{base}/{id}/schema")).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    let query = format!("{base}/{id}/query");
    let (status, _) = harness.post(&query, json!({ "sql": " " })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let limited = harness.limited_token().await;
    let body = Some(json!({ "sql": "SELECT 1" }));
    let (status, _) = harness
        .send(Method::POST, &query, Some(&limited), body)
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = harness.get(&format!("{base}/{id}/credentials")).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let foreign = format!("/api/resource-groups/{}/databases/{id}", other.id);
    assert_eq!(harness.get(&foreign).await.0, StatusCode::NOT_FOUND);
    let clusters = format!("/api/resource-groups/{}/kubernetes/{id}", group.id);
    assert_eq!(harness.get(&clusters).await.0, StatusCode::NOT_FOUND);

    let mut restored = database("copy");
    restored["restore"] = json!({ "source_id": id, "target_time": "2999-01-01T00:00:00Z" });
    let (status, body) = harness.post(&base, restored).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");

    ManagedServices::delete_by_id(id)
        .exec(&harness.db)
        .await
        .unwrap();
    remove_group(&harness, other.id).await;
    remove_group(&harness, group.id).await;
}
