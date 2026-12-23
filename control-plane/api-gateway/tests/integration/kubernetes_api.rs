use api_gateway::managed_services::claim_due;
use axum::http::{Method, StatusCode};
use entity::entities::{managed_services, resource_groups};
use entity::ManagedServices;
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::common::{harness, Harness};
use crate::support_a::insert_group;

fn cluster(name: &str) -> Value {
    json!({
        "name": name,
        "mode": "managed",
        "version": "v1.34",
        "control_plane": 3,
        "control_plane_size": { "cpu_millicores": 2000, "memory_bytes": 4294967296u64, "disk_gb": 40 },
        "pools": [],
    })
}

async fn setup() -> (Harness, resource_groups::Model, String) {
    std::env::set_var("CSFX_RKE2_IMAGES", "v1.34=registry.internal/rke2:v1.34");
    let harness = harness().await;
    let group = insert_group(&harness.db, harness.org_id).await;
    let base = format!("/api/resource-groups/{}/kubernetes", group.id);
    (harness, group, base)
}

async fn remove_group(harness: &Harness, id: Uuid) {
    resource_groups::Entity::delete_by_id(id)
        .exec(&harness.db)
        .await
        .unwrap();
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn clusters_are_validated_listed_and_marked_for_deletion() {
    let (harness, group, base) = setup().await;
    let limited = harness.limited_token().await;
    let (status, _) = harness
        .send(Method::POST, &base, Some(&limited), Some(cluster("prod")))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let mut invalid = cluster("prod");
    invalid["control_plane"] = json!(2);
    let (status, body) = harness.post(&base, invalid).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");

    let (status, created) = harness.post(&base, cluster("prod")).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["status"], "provisioning");
    let (status, body) = harness.post(&base, cluster("prod")).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");

    let id = created["id"].as_str().unwrap();
    let (status, _) = harness
        .send(
            Method::DELETE,
            &format!("{base}/{id}"),
            Some(&harness.token),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    let (_, listed) = harness.get(&base).await;
    assert_eq!(listed[0]["status"], "deleting");
    remove_group(&harness, group.id).await;
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn a_cluster_above_the_group_quota_is_refused() {
    let (harness, group, base) = setup().await;
    let quota = json!({ "cpu_millicores": 5000, "memory_bytes": 0, "storage_bytes": 0 });
    let (status, _) = harness
        .send(
            Method::PUT,
            &format!("/api/resource-groups/{}/quota", group.id),
            Some(&harness.token),
            Some(quota),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, body) = harness.post(&base, cluster("big")).await;

    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    remove_group(&harness, group.id).await;
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn two_reconcilers_never_claim_the_same_service() {
    let (harness, group, base) = setup().await;
    let (_, created) = harness.post(&base, cluster("claimed")).await;
    let id: Uuid = created["id"].as_str().unwrap().parse().unwrap();

    let (first, second) = tokio::join!(
        claim_due(&harness.db, Uuid::new_v4()),
        claim_due(&harness.db, Uuid::new_v4())
    );

    let holders = first
        .unwrap()
        .iter()
        .chain(second.unwrap().iter())
        .filter(|service| service.id == id)
        .count();
    assert_eq!(holders, 1);
    ManagedServices::delete_many()
        .filter(managed_services::Column::Id.eq(id))
        .exec(&harness.db)
        .await
        .unwrap();
    remove_group(&harness, group.id).await;
}
