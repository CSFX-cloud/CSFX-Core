use axum::http::{Method, StatusCode};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::common::{harness, Harness};
use crate::support_a::insert_group;

async fn member(harness: &Harness, permissions: &[&str]) -> (Uuid, String) {
    harness.token_with_permissions(permissions).await
}

async fn assign(harness: &Harness, group: Uuid, user: Uuid, role: Uuid) -> StatusCode {
    let uri = format!("/api/resource-groups/{group}/access/{user}");
    harness
        .admin(Method::PUT, &uri, Some(json!({ "role_id": role })))
        .await
        .0
}

async fn get_as(harness: &Harness, token: &str, uri: &str) -> (StatusCode, Value) {
    harness.send(Method::GET, uri, Some(token), None).await
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn a_group_role_grants_access_only_inside_that_group() {
    let harness = harness().await;
    let granted = insert_group(&harness.db, harness.org_id).await;
    let other = insert_group(&harness.db, harness.org_id).await;
    let (user_id, token) = member(&harness, &[]).await;
    let role = harness
        .role_with_permissions(&["resource_groups.view"])
        .await;
    let granted_uri = format!("/api/resource-groups/{}", granted.id);
    let other_uri = format!("/api/resource-groups/{}", other.id);

    assert_eq!(
        get_as(&harness, &token, &granted_uri).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        assign(&harness, granted.id, user_id, role).await,
        StatusCode::NO_CONTENT
    );

    assert_eq!(
        get_as(&harness, &token, &granted_uri).await.0,
        StatusCode::OK
    );
    assert_eq!(
        get_as(&harness, &token, &other_uri).await.0,
        StatusCode::FORBIDDEN
    );
    let (status, listed) = get_as(&harness, &token, "/api/resource-groups").await;
    assert_eq!(status, StatusCode::OK);
    let ids: Vec<&str> = listed
        .as_array()
        .unwrap()
        .iter()
        .map(|group| group["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, vec![granted.id.to_string()]);
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn removing_a_member_revokes_the_group_role() {
    let harness = harness().await;
    let group = insert_group(&harness.db, harness.org_id).await;
    let (user_id, token) = member(&harness, &[]).await;
    let role = harness
        .role_with_permissions(&["resource_groups.view"])
        .await;
    let uri = format!("/api/resource-groups/{}", group.id);
    assign(&harness, group.id, user_id, role).await;
    assert_eq!(get_as(&harness, &token, &uri).await.0, StatusCode::OK);

    let (status, _) = harness
        .admin(
            Method::DELETE,
            &format!("/api/resource-groups/{}/access/{user_id}", group.id),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(
        get_as(&harness, &token, &uri).await.0,
        StatusCode::FORBIDDEN
    );
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn members_list_names_users_and_roles() {
    let harness = harness().await;
    let group = insert_group(&harness.db, harness.org_id).await;
    let (user_id, _) = member(&harness, &[]).await;
    let role = harness
        .role_with_permissions(&["resource_groups.view"])
        .await;
    assign(&harness, group.id, user_id, role).await;

    let (status, members) = harness
        .get(&format!("/api/resource-groups/{}/access", group.id))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(members.as_array().unwrap().len(), 1);
    assert_eq!(members[0]["user_id"], user_id.to_string());
    assert!(members[0]["username"].is_string());
    assert!(members[0]["role_name"].is_string());
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn a_group_manager_cannot_grant_permissions_they_lack() {
    let harness = harness().await;
    let group = insert_group(&harness.db, harness.org_id).await;
    let (manager_id, manager_token) = member(&harness, &[]).await;
    let (target_id, _) = member(&harness, &[]).await;
    let manager_role = harness
        .role_with_permissions(&["resource_groups.view", "resource_groups.manage"])
        .await;
    let stronger_role = harness.role_with_permissions(&["volumes.manage"]).await;
    assign(&harness, group.id, manager_id, manager_role).await;

    let uri = format!("/api/resource-groups/{}/access/{target_id}", group.id);
    let (status, _) = harness
        .send(
            Method::PUT,
            &uri,
            Some(&manager_token),
            Some(json!({ "role_id": stronger_role })),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = harness
        .send(
            Method::PUT,
            &uri,
            Some(&manager_token),
            Some(json!({ "role_id": manager_role })),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn creating_resources_needs_the_permission_in_the_target_group() {
    let harness = harness().await;
    let granted = insert_group(&harness.db, harness.org_id).await;
    let other = insert_group(&harness.db, harness.org_id).await;
    let (user_id, token) = member(&harness, &[]).await;
    let role = harness.role_with_permissions(&["volumes.manage"]).await;
    assign(&harness, granted.id, user_id, role).await;

    for (group, forbidden) in [
        (Some(granted.id), false),
        (Some(other.id), true),
        (None, true),
    ] {
        let body = group
            .map(|id| json!({ "resource_group_id": id }))
            .unwrap_or(json!({}));
        let (status, _) = harness
            .send(Method::POST, "/api/volumes", Some(&token), Some(body))
            .await;
        assert_eq!(
            status == StatusCode::FORBIDDEN,
            forbidden,
            "{group:?} {status}"
        );
    }
}
