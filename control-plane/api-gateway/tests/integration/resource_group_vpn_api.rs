use axum::http::{Method, StatusCode};
use entity::entities::resource_group_vpn_peers;
use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, EntityTrait, PaginatorTrait, QueryFilter,
};
use serde_json::json;
use uuid::Uuid;

use crate::common::{harness, Harness};
use crate::support_a::{
    insert_agent, insert_api_key, insert_group, insert_workload, keyed, raw, unique, WorkloadSpec,
};

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn vpn_config_requires_an_online_wireguard_agent() {
    let harness = harness().await;
    let group = insert_group(&harness.db, harness.org_id).await;
    let uri = format!("/api/resource-groups/{}/vpn-config", group.id);
    assert_eq!(
        harness.post(&uri, json!({})).await.0,
        StatusCode::SERVICE_UNAVAILABLE
    );

    let offline = insert_agent(&harness.db, "worker", "Offline").await;
    insert_workload(
        &harness.db,
        WorkloadSpec::new(group.id, Some(offline.id), "running"),
    )
    .await;
    assert_eq!(
        harness.post(&uri, json!({})).await.0,
        StatusCode::SERVICE_UNAVAILABLE
    );
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn vpn_config_allocates_distinct_peers() {
    let harness = harness().await;
    let group = insert_group(&harness.db, harness.org_id).await;
    let prefix = group.internal_cidr.trim_end_matches(".0/24").to_string();
    let agent = insert_agent(&harness.db, "worker", "Online").await;
    insert_workload(
        &harness.db,
        WorkloadSpec::new(group.id, Some(agent.id), "running"),
    )
    .await;
    let uri = format!("/api/resource-groups/{}/vpn-config", group.id);

    let mut configs = Vec::new();
    for _ in 0..2 {
        let (status, headers, bytes) = raw(
            &harness,
            Method::POST,
            &uri,
            &[("authorization", &format!("Bearer {}", harness.token))],
            Vec::new(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(headers["content-disposition"]
            .to_str()
            .unwrap()
            .contains(".conf"));
        configs.push(String::from_utf8(bytes.to_vec()).unwrap());
    }
    assert!(configs[0].contains(&format!("Address = {prefix}.254/32")));
    assert!(configs[1].contains(&format!("Address = {prefix}.253/32")));
    assert!(configs[0].contains(&format!("DNS = {prefix}.2, svc.")));
    assert!(configs[0].contains(&format!("AllowedIPs = {prefix}.0/24")));
    let peers = resource_group_vpn_peers::Entity::find()
        .filter(resource_group_vpn_peers::Column::ResourceGroupId.eq(group.id))
        .all(&harness.db)
        .await
        .unwrap();
    assert_eq!(peers.len(), 2);
    assert!(peers.iter().all(|peer| peer.user_id == harness.admin_id));
    let (status, listed) = harness
        .get(&format!("/api/resource-groups/{}/vpn/peers", group.id))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(listed.as_array().unwrap().len(), 2);
    assert!(listed[0]["username"].is_string());
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn vpn_peers_are_listed_for_agents() {
    let harness = harness().await;
    let group = insert_group(&harness.db, harness.org_id).await;
    let agent = insert_agent(&harness.db, "worker", "Online").await;
    let key = insert_api_key(&harness.db, agent.id).await;
    let uri = format!("/api/resource-groups/{}/vpn-peers", group.id);
    assert_eq!(
        keyed(&harness, Method::GET, &uri, &key, None).await.1,
        json!([])
    );

    ActiveModelTrait::insert(
        resource_group_vpn_peers::ActiveModel {
            id: ActiveValue::Set(Uuid::new_v4()),
            resource_group_id: ActiveValue::Set(group.id),
            user_id: ActiveValue::Set(harness.admin_id),
            client_public_key: ActiveValue::Set("client-key".to_string()),
            client_tunnel_ip: ActiveValue::Set("10.1.1.9".to_string()),
            created_at: ActiveValue::Set(chrono::Utc::now().naive_utc()),
        },
        &harness.db,
    )
    .await
    .unwrap();
    let (_, peers) = keyed(&harness, Method::GET, &uri, &key, None).await;
    assert_eq!(peers[0]["client_public_key"], "client-key");
    assert_eq!(peers[0]["client_tunnel_ip"], "10.1.1.9");
}

async fn insert_owned_peer(harness: &Harness, group_id: Uuid, user_id: Uuid) -> Uuid {
    let id = Uuid::new_v4();
    ActiveModelTrait::insert(
        resource_group_vpn_peers::ActiveModel {
            id: ActiveValue::Set(id),
            resource_group_id: ActiveValue::Set(group_id),
            user_id: ActiveValue::Set(user_id),
            client_public_key: ActiveValue::Set(unique("key")),
            client_tunnel_ip: ActiveValue::Set("10.1.1.9".to_string()),
            created_at: ActiveValue::Set(chrono::Utc::now().naive_utc()),
        },
        &harness.db,
    )
    .await
    .unwrap();
    id
}

async fn peers_of(harness: &Harness, user_id: Uuid) -> u64 {
    resource_group_vpn_peers::Entity::find()
        .filter(resource_group_vpn_peers::Column::UserId.eq(user_id))
        .count(&harness.db)
        .await
        .unwrap()
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn vpn_config_is_denied_to_viewers() {
    let harness = harness().await;
    let group = insert_group(&harness.db, harness.org_id).await;
    let (_, viewer) = harness
        .token_with_permissions(&["resource_groups.view"])
        .await;
    let uri = format!("/api/resource-groups/{}/vpn-config", group.id);
    let (status, _) = harness
        .send(Method::POST, &uri, Some(&viewer), Some(json!({})))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = harness.send(Method::GET, &uri, Some(&viewer), None).await;
    assert_ne!(status, StatusCode::OK);
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn vpn_peer_can_be_revoked() {
    let harness = harness().await;
    let group = insert_group(&harness.db, harness.org_id).await;
    let peer_id = insert_owned_peer(&harness, group.id, harness.admin_id).await;
    let uri = format!("/api/resource-groups/{}/vpn-peers/{peer_id}", group.id);
    let (status, _) = harness.admin(Method::DELETE, &uri, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = harness.admin(Method::DELETE, &uri, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn vpn_peers_are_removed_with_their_owner() {
    let harness = harness().await;
    let group = insert_group(&harness.db, harness.org_id).await;
    let (owner_id, _, _) = harness.user_with_token().await;
    insert_owned_peer(&harness, group.id, owner_id).await;
    assert_eq!(peers_of(&harness, owner_id).await, 1);
    let (status, _) = harness
        .admin(
            Method::DELETE,
            &format!("/api/organization/users/{owner_id}"),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(peers_of(&harness, owner_id).await, 0);
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn vpn_peers_are_removed_when_manage_permission_is_lost() {
    let harness = harness().await;
    let group = insert_group(&harness.db, harness.org_id).await;
    let (owner_id, _) = harness
        .token_with_permissions(&["resource_groups.manage"])
        .await;
    insert_owned_peer(&harness, group.id, owner_id).await;
    let viewer_role = harness
        .role_with_permissions(&["resource_groups.view"])
        .await;
    let (status, _) = harness
        .admin(
            Method::PUT,
            &format!("/api/organization/users/{owner_id}/role"),
            Some(json!({"role_id": viewer_role})),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(peers_of(&harness, owner_id).await, 0);
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn a_reported_wireguard_port_reaches_peers_and_vpn_config() {
    let harness = harness().await;
    let group = insert_group(&harness.db, harness.org_id).await;
    let agent = insert_agent(&harness.db, "worker", "Online").await;
    let key = insert_api_key(&harness.db, agent.id).await;
    insert_workload(
        &harness.db,
        WorkloadSpec::new(group.id, Some(agent.id), "running"),
    )
    .await;
    let peers_uri = format!("/api/resource-groups/{}/peers", group.id);
    let port_uri = format!("/api/resource-groups/{}/wg-port", group.id);

    let (_, peers) = keyed(&harness, Method::GET, &peers_uri, &key, None).await;
    assert!(peers[0]["wg_listen_port"].is_null());

    for port in [50123, 50124] {
        let (status, _) = keyed(
            &harness,
            Method::PUT,
            &port_uri,
            &key,
            Some(json!({ "port": port })),
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT);
    }
    let (status, _) = keyed(
        &harness,
        Method::PUT,
        &port_uri,
        &key,
        Some(json!({ "port": 80 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (_, peers) = keyed(&harness, Method::GET, &peers_uri, &key, None).await;
    assert_eq!(peers[0]["wg_listen_port"], 50124);

    let (status, _, bytes) = raw(
        &harness,
        Method::POST,
        &format!("/api/resource-groups/{}/vpn-config", group.id),
        &[("authorization", &format!("Bearer {}", harness.token))],
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let config = String::from_utf8(bytes.to_vec()).unwrap();
    assert!(config.contains("Endpoint = 192.0.2.10:50124"), "{config}");
}
