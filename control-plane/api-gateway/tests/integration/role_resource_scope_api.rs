use api_gateway::auth::jwt::create_jwt;
use axum::http::{Method, StatusCode};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::common::{create_user, harness, Harness};
use crate::support_a::{insert_group, insert_workload, WorkloadSpec};

async fn permission_ids(harness: &Harness, names: &[&str]) -> Vec<Uuid> {
    let mut ids = Vec::new();
    for name in names {
        ids.push(harness.permission_id(name).await);
    }
    ids
}

pub async fn scoped_role(
    harness: &Harness,
    permissions: &[&str],
    groups: Option<&[Uuid]>,
) -> Value {
    let body = json!({
        "name": format!("scoped-{}", Uuid::new_v4().simple()),
        "description": null,
        "permission_ids": permission_ids(harness, permissions).await,
        "restrict_resource_groups": groups.is_some(),
        "resource_group_ids": groups.unwrap_or_default(),
    });
    let (status, role) = harness.post("/api/roles", body).await;
    assert_eq!(status, StatusCode::CREATED, "{role}");
    role
}

pub async fn token_with_role(harness: &Harness, role: &Value) -> String {
    let role_id: Uuid = role["id"].as_str().unwrap().parse().unwrap();
    let (id, name) = create_user(&harness.db, harness.org_id, role_id).await;
    create_jwt(id, name).unwrap()
}

async fn status_of(
    harness: &Harness,
    token: &str,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> StatusCode {
    harness.send(method, uri, Some(token), body).await.0
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn a_restricted_role_only_reaches_its_resource_groups() {
    let harness = harness().await;
    let allowed = insert_group(&harness.db, harness.org_id).await;
    let hidden = insert_group(&harness.db, harness.org_id).await;
    let role = scoped_role(&harness, &["resource_groups.view"], Some(&[allowed.id])).await;
    let token = token_with_role(&harness, &role).await;

    let allowed_uri = format!("/api/resource-groups/{}", allowed.id);
    let hidden_uri = format!("/api/resource-groups/{}", hidden.id);
    assert_eq!(
        status_of(&harness, &token, Method::GET, &allowed_uri, None).await,
        StatusCode::OK
    );
    assert_eq!(
        status_of(&harness, &token, Method::GET, &hidden_uri, None).await,
        StatusCode::FORBIDDEN
    );

    let (status, listed) = harness
        .send(Method::GET, "/api/resource-groups", Some(&token), None)
        .await;
    assert_eq!(status, StatusCode::OK);
    let ids: Vec<&str> = listed
        .as_array()
        .unwrap()
        .iter()
        .map(|group| group["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, vec![allowed.id.to_string()]);
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn an_unrestricted_role_still_reaches_every_group() {
    let harness = harness().await;
    let group = insert_group(&harness.db, harness.org_id).await;
    let role = scoped_role(&harness, &["resource_groups.view"], None).await;
    let token = token_with_role(&harness, &role).await;
    let uri = format!("/api/resource-groups/{}", group.id);
    assert_eq!(
        status_of(&harness, &token, Method::GET, &uri, None).await,
        StatusCode::OK
    );
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn creating_resources_is_limited_to_the_role_scope() {
    let harness = harness().await;
    let allowed = insert_group(&harness.db, harness.org_id).await;
    let hidden = insert_group(&harness.db, harness.org_id).await;
    let role = scoped_role(&harness, &["volumes.manage"], Some(&[allowed.id])).await;
    let token = token_with_role(&harness, &role).await;

    for (group, forbidden) in [
        (Some(allowed.id), false),
        (Some(hidden.id), true),
        (None, true),
    ] {
        let body = group
            .map(|id| json!({ "resource_group_id": id }))
            .unwrap_or(json!({}));
        let status = status_of(&harness, &token, Method::POST, "/api/volumes", Some(body)).await;
        assert_eq!(
            status == StatusCode::FORBIDDEN,
            forbidden,
            "{group:?} {status}"
        );
    }
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn changing_the_scope_takes_effect_and_can_be_lifted() {
    let harness = harness().await;
    let first = insert_group(&harness.db, harness.org_id).await;
    let second = insert_group(&harness.db, harness.org_id).await;
    let role = scoped_role(&harness, &["resource_groups.view"], Some(&[first.id])).await;
    let token = token_with_role(&harness, &role).await;
    let second_uri = format!("/api/resource-groups/{}", second.id);
    assert_eq!(
        status_of(&harness, &token, Method::GET, &second_uri, None).await,
        StatusCode::FORBIDDEN
    );

    let update = |restrict: bool, groups: Vec<Uuid>| {
        json!({
            "name": role["name"],
            "description": null,
            "permission_ids": role["permission_ids"],
            "restrict_resource_groups": restrict,
            "resource_group_ids": groups,
        })
    };
    let uri = format!("/api/roles/{}", role["id"].as_str().unwrap());
    let (status, updated) = harness
        .admin(
            Method::PUT,
            &uri,
            Some(update(true, vec![first.id, second.id])),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["resource_group_ids"].as_array().unwrap().len(), 2);
    assert_eq!(
        status_of(&harness, &token, Method::GET, &second_uri, None).await,
        StatusCode::OK
    );

    let (_, lifted) = harness
        .admin(Method::PUT, &uri, Some(update(false, vec![first.id])))
        .await;
    assert_eq!(lifted["restrict_resource_groups"], false);
    assert!(lifted["resource_group_ids"].as_array().unwrap().is_empty());
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn roles_reject_unknown_resource_groups() {
    let harness = harness().await;
    let body = json!({
        "name": format!("ghost-{}", Uuid::new_v4().simple()),
        "description": null,
        "permission_ids": [],
        "restrict_resource_groups": true,
        "resource_group_ids": [Uuid::new_v4()],
    });
    assert_eq!(
        harness.post("/api/roles", body).await.0,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn a_restricted_role_manager_cannot_widen_the_scope() {
    let harness = harness().await;
    let own = insert_group(&harness.db, harness.org_id).await;
    let foreign = insert_group(&harness.db, harness.org_id).await;
    let manager_role = scoped_role(
        &harness,
        &["roles.manage", "resource_groups.view"],
        Some(&[own.id]),
    )
    .await;
    let token = token_with_role(&harness, &manager_role).await;
    let view = permission_ids(&harness, &["resource_groups.view"]).await;
    for (restrict, groups, expected) in [
        (false, vec![], StatusCode::FORBIDDEN),
        (true, vec![foreign.id], StatusCode::FORBIDDEN),
        (true, vec![own.id, foreign.id], StatusCode::FORBIDDEN),
        (true, vec![own.id], StatusCode::CREATED),
    ] {
        let body = json!({
            "name": format!("child-{}", Uuid::new_v4().simple()),
            "description": null,
            "permission_ids": view,
            "restrict_resource_groups": restrict,
            "resource_group_ids": groups,
        });
        let status = status_of(&harness, &token, Method::POST, "/api/roles", Some(body)).await;
        assert_eq!(status, expected);
    }
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn resource_counts_follow_the_role_scope_and_permissions() {
    let harness = harness().await;
    let allowed = insert_group(&harness.db, harness.org_id).await;
    let hidden = insert_group(&harness.db, harness.org_id).await;
    for group in [allowed.id, allowed.id, hidden.id] {
        insert_workload(&harness.db, WorkloadSpec::new(group, None, "running")).await;
    }
    let permissions = ["resource_groups.view", "workloads.view"];
    let role = scoped_role(&harness, &permissions, Some(&[allowed.id])).await;
    let token = token_with_role(&harness, &role).await;
    let uri = "/api/system/resource-counts";

    let (status, counts) = harness.send(Method::GET, uri, Some(&token), None).await;
    assert_eq!(status, StatusCode::OK);
    let expected =
        json!({ "resource_groups": 1, "vms": 0, "containers": 2, "volumes": 0, "buckets": 0 });
    assert_eq!(counts, expected);
    assert_eq!(
        harness.send(Method::GET, uri, None, None).await.0,
        StatusCode::UNAUTHORIZED
    );
}
