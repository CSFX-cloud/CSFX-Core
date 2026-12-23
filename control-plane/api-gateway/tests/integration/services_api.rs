use axum::http::{Method, StatusCode};
use entity::entities::{resource_groups, workloads};
use sea_orm::{ActiveModelTrait, ActiveValue::Set, EntityTrait, IntoActiveModel};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::common::{harness, Harness};
use crate::support_a::{
    insert_agent, insert_api_key, insert_group, insert_workload, keyed, WorkloadSpec,
};

async fn create_service(harness: &Harness, group: Uuid, name: &str) -> (StatusCode, Value) {
    let body = json!({
        "name": name,
        "selector": "api",
        "ports": [{ "port": 80, "target_port": 8080 }],
    });
    harness
        .post(&format!("/api/resource-groups/{group}/services"), body)
        .await
}

async fn remove_group(harness: &Harness, id: Uuid) {
    resource_groups::Entity::delete_by_id(id)
        .exec(&harness.db)
        .await
        .unwrap();
}

fn top_host(cidr: &str, below: u8) -> String {
    let prefix = cidr.trim_end_matches("0/24");
    format!("{prefix}{}", 254 - below)
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn services_take_addresses_from_the_top_of_the_group() {
    let harness = harness().await;
    let group = insert_group(&harness.db, harness.org_id).await;

    let (status, first) = create_service(&harness, group.id, "api").await;
    assert_eq!(status, StatusCode::CREATED, "{first}");
    assert_eq!(first["vip"], top_host(&group.internal_cidr, 0));
    let (status, second) = create_service(&harness, group.id, "web").await;
    assert_eq!(status, StatusCode::CREATED, "{second}");
    assert_eq!(second["vip"], top_host(&group.internal_cidr, 1));
    let (status, body) = create_service(&harness, group.id, "api").await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");

    remove_group(&harness, group.id).await;
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn agents_receive_the_guest_addresses_behind_a_service() {
    let harness = harness().await;
    let group = insert_group(&harness.db, harness.org_id).await;
    let agent = insert_agent(&harness.db, "worker", "Online").await;
    let key = insert_api_key(&harness.db, agent.id).await;
    let mut spec = WorkloadSpec::new(group.id, Some(agent.id), "running");
    spec.guest_ip = Some("10.0.0.9".to_string());
    let member = insert_workload(&harness.db, spec).await;
    let mut active = member.into_active_model();
    active.spread_key = Set(Some("api".to_string()));
    active.update(&harness.db).await.unwrap();
    create_service(&harness, group.id, "api").await;

    let uri = format!("/api/resource-groups/{}/service-endpoints", group.id);
    let (status, body) = keyed(&harness, Method::GET, &uri, &key, None).await;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body[0]["backends"], json!(["10.0.0.9"]));
    let (status, _) = harness.send(Method::GET, &uri, None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    remove_group(&harness, group.id).await;
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn users_cannot_change_a_managed_workload_or_claim_ownership() {
    let harness = harness().await;
    let group = insert_group(&harness.db, harness.org_id).await;
    let spec = WorkloadSpec::new(group.id, None, "pending");
    let workload = insert_workload(&harness.db, spec).await;
    let id = workload.id;
    let mut active = workload.into_active_model();
    active.managed_service_id = Set(Some(Uuid::new_v4()));
    active.update(&harness.db).await.unwrap();

    for (method, uri) in [
        (Method::DELETE, format!("/api/workloads/{id}")),
        (Method::POST, format!("/api/workloads/{id}/stop")),
        (Method::PATCH, format!("/api/workloads/{id}")),
    ] {
        let (status, _) = harness
            .send(method.clone(), &uri, Some(&harness.token), Some(json!({})))
            .await;
        assert_eq!(status, StatusCode::CONFLICT, "{method} {uri}");
    }
    let claim = json!({ "resource_group_id": group.id, "managed_service_id": Uuid::new_v4() });
    let (status, _) = harness.post("/api/workloads", claim).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    workloads::Entity::delete_by_id(id)
        .exec(&harness.db)
        .await
        .unwrap();
    remove_group(&harness, group.id).await;
}
