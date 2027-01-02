use axum::http::{Method, StatusCode};
use axum::Router;
use chrono::{Duration, NaiveDateTime, Utc};
use object_storage::db::access_keys;
use object_storage::garage::{GarageClient, S3Client};
use object_storage::services::key_expiry;
use serde_json::{json, Value};

use crate::common::{call, create_named_bucket, database, garage_at, router_for};

const LIFETIME_SECONDS: i64 = 5;

fn required(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} must be set"))
}

fn real_garage() -> GarageClient {
    garage_at(required("GARAGE_ADMIN_URL"), required("GARAGE_ADMIN_TOKEN"))
}

fn real_s3() -> S3Client {
    S3Client::new(required("GARAGE_S3_URL"))
}

async fn real_bucket(app: &Router) -> Value {
    let (status, bucket) = create_named_bucket(app, "expiry").await;
    assert_eq!(status, StatusCode::CREATED, "{bucket}");
    bucket
}

async fn create_key(app: &Router, bucket: &Value, expires_at: Option<NaiveDateTime>) -> Value {
    let uri = format!("/buckets/{}/keys", bucket["id"].as_str().unwrap());
    let body = json!({"name": "external", "expires_at": expires_at});
    let (status, key) = call(app, Method::POST, &uri, Some(body)).await;
    assert_eq!(status, StatusCode::CREATED);
    key
}

async fn list_with(bucket: &Value, key: &Value) -> Result<(), String> {
    real_s3()
        .list_objects(
            bucket["global_alias"].as_str().unwrap(),
            key["garage_key_id"].as_str().unwrap(),
            key["secret_access_key"].as_str().unwrap(),
            "",
            "",
            None,
        )
        .await
        .map(|_| ())
        .map_err(|e| format!("{e:#}"))
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL and garage via GARAGE_ADMIN_URL"]
async fn garage_rejects_a_key_after_its_expiry() {
    let app = router_for(real_garage(), real_s3()).await;
    let bucket = real_bucket(&app).await;
    let expires_at = (Utc::now() + Duration::seconds(LIFETIME_SECONDS)).naive_utc();
    let limited = create_key(&app, &bucket, Some(expires_at)).await;
    let unlimited = create_key(&app, &bucket, None).await;
    list_with(&bucket, &limited).await.unwrap();

    tokio::time::sleep(std::time::Duration::from_secs(LIFETIME_SECONDS as u64 + 1)).await;

    let rejection = list_with(&bucket, &limited).await.unwrap_err();
    assert!(rejection.contains("has expired"), "{rejection}");
    list_with(&bucket, &unlimited).await.unwrap();
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL and garage via GARAGE_ADMIN_URL"]
async fn existing_keys_are_limited_afterwards() {
    let db = database().await;
    let app = router_for(real_garage(), real_s3()).await;
    let bucket = real_bucket(&app).await;
    let key = create_key(&app, &bucket, None).await;
    access_keys::insert(
        &db,
        bucket["id"].as_str().unwrap().parse().unwrap(),
        "created before expiry was enforced",
        key["garage_key_id"].as_str().unwrap(),
        "readwrite",
        Some((Utc::now() - Duration::hours(1)).naive_utc()),
    )
    .await
    .unwrap();
    list_with(&bucket, &key).await.unwrap();

    key_expiry::apply_once(&db, &real_garage()).await.unwrap();

    let rejection = list_with(&bucket, &key).await.unwrap_err();
    assert!(rejection.contains("has expired"), "{rejection}");
}
