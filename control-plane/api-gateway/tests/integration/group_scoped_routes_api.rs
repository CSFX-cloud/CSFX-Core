use axum::http::{Method, StatusCode};
use chrono::Utc;
use entity::entities::{
    audit_log, exports, failover_events, logs, managed_services, resource_groups, volumes,
    workloads,
};
use sea_orm::{ActiveModelTrait, ActiveValue::Set, IntoActiveModel};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::common::Harness;
use crate::role_resource_scope_api::{scoped_role, token_with_role};
use crate::support_a::{
    insert_agent, insert_group, insert_log, insert_network, insert_volume, insert_workload,
    list_upstream, raw, scripted_harness, unique, LogSpec, WorkloadSpec,
};

struct Fixture {
    harness: Harness,
    own: resource_groups::Model,
    foreign: resource_groups::Model,
    token: String,
}

impl Fixture {
    async fn new(permissions: &[&str]) -> Self {
        let harness = scripted_harness().await;
        let own = insert_group(&harness.db, harness.org_id).await;
        let foreign = insert_group(&harness.db, harness.org_id).await;
        let role = scoped_role(&harness, permissions, Some(&[own.id])).await;
        let token = token_with_role(&harness, &role).await;
        Self {
            harness,
            own,
            foreign,
            token,
        }
    }

    async fn send(&self, method: Method, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
        self.harness
            .send(method, uri, Some(&self.token), body)
            .await
    }

    async fn status(&self, method: Method, uri: &str, body: Option<Value>) -> StatusCode {
        self.send(method, uri, body).await.0
    }

    async fn workload(&self, group: Uuid) -> workloads::Model {
        insert_workload(&self.harness.db, WorkloadSpec::new(group, None, "running")).await
    }

    async fn volume(&self, group: Uuid) -> volumes::Model {
        let mut volume = insert_volume(&self.harness.db, None, None)
            .await
            .into_active_model();
        volume.resource_group_id = Set(Some(group));
        volume.update(&self.harness.db).await.unwrap()
    }

    async fn export(&self, scope_kind: &str, scope_id: Option<Uuid>) -> Uuid {
        let id = Uuid::new_v4();
        exports::ActiveModel {
            id: Set(id),
            scope_kind: Set(scope_kind.to_string()),
            scope_id: Set(scope_id),
            kind: Set("full".to_string()),
            target: Set(None),
            status: Set("completed".to_string()),
            manifest: Set(None),
            error: Set(None),
            created_by: Set(None),
            created_at: Set(Utc::now().into()),
            finished_at: Set(None),
        }
        .insert(&self.harness.db)
        .await
        .unwrap();
        id
    }
}

fn ids(items: &Value) -> Vec<&str> {
    items
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_str().unwrap())
        .collect()
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn networks_of_other_groups_are_hidden_and_refused() {
    let fixture = Fixture::new(&["networks.view", "networks.manage"]).await;
    let db = &fixture.harness.db;
    let own = insert_network(db, Some(fixture.own.id)).await;
    let foreign = insert_network(db, Some(fixture.foreign.id)).await;
    let ungrouped = insert_network(db, None).await;

    for (network, expected) in [
        (&own, StatusCode::OK),
        (&foreign, StatusCode::FORBIDDEN),
        (&ungrouped, StatusCode::FORBIDDEN),
    ] {
        let uri = format!("/api/networks/{}", network.id);
        let member_uri = format!("{uri}/members/{}", Uuid::new_v4());
        for (method, uri) in [
            (Method::GET, uri.clone()),
            (Method::DELETE, uri.clone()),
            (Method::GET, format!("{uri}/policies")),
            (Method::POST, format!("{uri}/policies")),
            (Method::GET, format!("{uri}/members")),
            (Method::DELETE, member_uri),
        ] {
            let status = fixture.status(method.clone(), &uri, None).await;
            assert_eq!(status, expected, "{method} {uri}");
        }
    }

    let (status, listed) = fixture.send(Method::GET, "/api/networks", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(ids(&listed), vec![own.id.to_string()]);
    let (_, all) = fixture.harness.get("/api/networks").await;
    for network in [&own, &foreign, &ungrouped] {
        assert!(ids(&all).contains(&network.id.to_string().as_str()));
    }
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn networks_only_accept_groups_and_workloads_of_the_role() {
    let fixture = Fixture::new(&["networks.manage"]).await;
    let network = insert_network(&fixture.harness.db, Some(fixture.own.id)).await;
    let members = format!("/api/networks/{}/members", network.id);
    let own = fixture.workload(fixture.own.id).await;
    let foreign = fixture.workload(fixture.foreign.id).await;
    for (uri, body, expected) in [
        (
            "/api/networks",
            json!({ "resource_group_id": fixture.own.id }),
            StatusCode::OK,
        ),
        (
            "/api/networks",
            json!({ "resource_group_id": fixture.foreign.id }),
            StatusCode::FORBIDDEN,
        ),
        ("/api/networks", json!({}), StatusCode::FORBIDDEN),
        (
            members.as_str(),
            json!({ "workload_id": own.id }),
            StatusCode::OK,
        ),
        (
            members.as_str(),
            json!({ "workload_id": foreign.id }),
            StatusCode::FORBIDDEN,
        ),
        (
            members.as_str(),
            json!({}),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
    ] {
        let status = fixture.status(Method::POST, uri, Some(body.clone())).await;
        assert_eq!(status, expected, "{uri} {body}");
    }
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn logs_are_limited_to_workloads_of_the_role_without_the_audit_log() {
    let fixture = Fixture::new(&["logs.view"]).await;
    let db = &fixture.harness.db;
    let own = fixture.workload(fixture.own.id).await;
    let foreign = fixture.workload(fixture.foreign.id).await;
    let service = unique("scoped");
    let mut visible = None;
    for (workload, message) in [
        (Some(own.id), "own-line"),
        (Some(foreign.id), "foreign-line"),
        (None, "platform-line"),
    ] {
        let spec = LogSpec {
            service: &service,
            level: "INFO",
            kind: "system",
            message,
            action: None,
        };
        let mut entry = insert_log(db, spec).await.into_active_model();
        entry.workload_id = Set(workload);
        visible.get_or_insert(entry.update(db).await.unwrap());
    }
    insert_audit(&fixture, visible.unwrap()).await;

    let base = format!("service={service}");
    for uri in [
        format!("/api/logs?{base}"),
        format!("/api/logs?{base}&cursor="),
    ] {
        let (status, page) = fixture.send(Method::GET, &uri, None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(page["entries"].as_array().unwrap().len(), 1, "{page}");
        assert_eq!(page["entries"][0]["message"], "own-line");
    }
    let (_, audit) = fixture
        .send(Method::GET, &format!("/api/logs?{base}&kind=user"), None)
        .await;
    assert_eq!(audit["total"], 0);

    let (_, facets) = fixture
        .send(Method::GET, &format!("/api/logs/facets?{base}"), None)
        .await;
    assert_eq!(facets["kinds"], json!([{ "value": "system", "count": 1 }]));
    let (_, trend) = fixture
        .send(Method::GET, &format!("/api/logs/trend?{base}"), None)
        .await;
    let counted: i64 = trend
        .as_array()
        .unwrap()
        .iter()
        .map(|point| point["count"].as_i64().unwrap())
        .sum();
    assert_eq!(counted, 1);

    let uri = format!("/api/logs/export?{base}");
    let bearer = format!("Bearer {}", fixture.token);
    let headers = [("authorization", bearer.as_str())];
    let (status, _, exported) =
        raw(&fixture.harness, Method::GET, &uri, &headers, Vec::new()).await;
    assert_eq!(status, StatusCode::OK);
    let exported = String::from_utf8(exported.to_vec()).unwrap();
    assert!(exported.contains("own-line"));
    assert!(!exported.contains("foreign-line") && !exported.contains("platform-line"));

    let (_, all) = fixture.harness.get(&format!("/api/logs?{base}")).await;
    assert_eq!(all["total"], 3);
    let (_, all_audit) = fixture
        .harness
        .get(&format!("/api/logs?{base}&kind=user"))
        .await;
    assert_eq!(all_audit["total"], 1);
}

async fn insert_audit(fixture: &Fixture, entry: logs::Model) {
    audit_log::ActiveModel {
        id: Set(Uuid::new_v4()),
        service: Set(entry.service),
        level: Set(entry.level),
        classification: Set("audit".to_string()),
        message: Set("audit-line".to_string()),
        agent_id: Set(None),
        workload_id: Set(entry.workload_id),
        organization_id: Set(None),
        created_at: Set(entry.created_at),
        kind: Set("user".to_string()),
        actor_user_id: Set(None),
        action: Set(Some("create".to_string())),
        target_type: Set(None),
        target_id: Set(None),
        fields: Set(json!({})),
        occurrences: Set(1),
        last_seen_at: Set(entry.last_seen_at),
    }
    .insert(&fixture.harness.db)
    .await
    .unwrap();
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn exports_of_other_groups_are_refused() {
    let fixture =
        Fixture::new(&["system.manage", "resource_groups.manage", "volumes.manage"]).await;
    let own_volume = fixture.volume(fixture.own.id).await;
    let foreign_volume = fixture.volume(fixture.foreign.id).await;
    let own_workload = fixture.workload(fixture.own.id).await;
    let scopes = [
        ("resource_group", Some(fixture.own.id), false),
        ("volume", Some(own_volume.id), false),
        ("resource_group", Some(fixture.foreign.id), true),
        ("volume", Some(foreign_volume.id), true),
        ("volume", Some(Uuid::new_v4()), true),
        ("config", None, true),
        ("full", None, true),
    ];
    let mut allowed = vec![fixture.export("workload", Some(own_workload.id)).await];
    let mut refused = Vec::new();
    for (kind, id, forbidden) in scopes {
        let body = json!({ "scope": { "kind": kind, "id": id }, "target": "missing-target" });
        let status = fixture
            .status(Method::POST, "/api/exports", Some(body))
            .await;
        assert_eq!(
            status == StatusCode::FORBIDDEN,
            forbidden,
            "{kind} {status}"
        );

        let export = fixture.export(kind, id).await;
        let list = if forbidden {
            &mut refused
        } else {
            &mut allowed
        };
        list.push(export);
    }
    let (status, listed) = fixture.send(Method::GET, "/api/exports", None).await;
    assert_eq!(status, StatusCode::OK);
    let mut listed = ids(&listed);
    listed.sort_unstable();
    let mut expected: Vec<String> = allowed.iter().map(Uuid::to_string).collect();
    expected.sort_unstable();
    assert_eq!(listed, expected);

    for id in allowed {
        let uri = format!("/api/exports/{id}");
        assert_eq!(
            fixture.status(Method::GET, &uri, None).await,
            StatusCode::OK
        );
    }
    for id in refused {
        for (method, uri) in [
            (Method::GET, format!("/api/exports/{id}")),
            (
                Method::GET,
                format!("/api/exports/{id}/artifacts/manifest.json"),
            ),
            (Method::POST, format!("/api/exports/{id}/restore")),
        ] {
            let status = fixture.status(method, &uri, Some(json!({}))).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{uri}");
        }
    }
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn topology_only_shows_resources_of_the_role() {
    let permissions = [
        "agents.view",
        "workloads.view",
        "volumes.view",
        "resource_groups.view",
    ];
    let fixture = Fixture::new(&permissions).await;
    let own_workload = fixture.workload(fixture.own.id).await;
    let own_volume = fixture.volume(fixture.own.id).await;
    let foreign_workload = fixture.workload(fixture.foreign.id).await;
    let foreign_volume = fixture.volume(fixture.foreign.id).await;

    let (status, topology) = fixture.send(Method::GET, "/api/topology", None).await;
    assert_eq!(status, StatusCode::OK);
    let mut scoped: Vec<&str> = ids(&topology["nodes"])
        .into_iter()
        .filter(|id| !id.starts_with("agent:") && *id != "cluster")
        .collect();
    scoped.sort_unstable();
    assert_eq!(
        scoped,
        [
            format!("rg:{}", fixture.own.id),
            format!("volume:{}", own_volume.id),
            format!("workload:{}", own_workload.id),
        ]
    );
    let text = topology.to_string();
    assert!(!text.contains(&foreign_workload.id.to_string()));
    assert!(!text.contains(&foreign_volume.id.to_string()));
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn global_routes_stay_reachable_and_missing_resources_are_not_found() {
    let fixture = Fixture::new(&["resource_groups.view", "volumes.view"]).await;
    for uri in [
        "/api/profile",
        "/api/organization",
        "/api/system/stats",
        "/api/resource-groups/suggest-cidr",
    ] {
        let status = fixture.status(Method::GET, uri, None).await;
        assert_eq!(status, StatusCode::OK, "{uri}");
    }
    let missing = format!("/api/exports/{}", Uuid::new_v4());
    assert_eq!(
        fixture.status(Method::GET, &missing, None).await,
        StatusCode::NOT_FOUND
    );
}

async fn insert_event(
    fixture: &Fixture,
    agent_id: Option<Uuid>,
    service_id: Option<Uuid>,
    affected: Option<Value>,
) -> String {
    let event = failover_events::ActiveModel {
        id: Set(Uuid::new_v4()),
        agent_id: Set(agent_id),
        event_type: Set("scoped".to_string()),
        affected_workloads: Set(affected),
        created_at: Set(Utc::now().naive_utc()),
        severity: Set("warning".to_string()),
        status: Set("open".to_string()),
        managed_service_id: Set(service_id),
        ..Default::default()
    }
    .insert(&fixture.harness.db)
    .await
    .unwrap();
    let mut item = json!(event);
    item.as_object_mut().unwrap().remove("managed_service_id");
    list_upstream("/events", item);
    event.id.to_string()
}

async fn insert_service(fixture: &Fixture, group: Uuid) -> Uuid {
    let id = Uuid::new_v4();
    managed_services::ActiveModel {
        id: Set(id),
        resource_group_id: Set(group),
        kind: Set("postgresql".to_string()),
        name: Set(unique("service")),
        spec: Set(json!({})),
        status: Set("degraded".to_string()),
        version: Set(1),
        attempts: Set(0),
        created_at: Set(Utc::now().naive_utc()),
        ..Default::default()
    }
    .insert(&fixture.harness.db)
    .await
    .unwrap();
    id
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn events_hide_services_and_workloads_of_other_groups() {
    let fixture = Fixture::new(&["agents.view"]).await;
    let agent = insert_agent(&fixture.harness.db, "worker", "Online").await;
    let own = fixture.workload(fixture.own.id).await;
    let foreign = fixture.workload(fixture.foreign.id).await;
    let own_service = insert_service(&fixture, fixture.own.id).await;
    let foreign_service = insert_service(&fixture, fixture.foreign.id).await;
    let affected = json!([own.id, foreign.id]);
    let node = insert_event(&fixture, Some(agent.id), None, Some(affected.clone())).await;
    let visible = insert_event(&fixture, None, Some(own_service), None).await;
    let hidden = insert_event(&fixture, None, Some(foreign_service), None).await;
    let orphaned = insert_event(&fixture, None, None, None).await;

    let (status, events) = fixture.send(Method::GET, "/api/events", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(ids(&events), [node.as_str(), visible.as_str()]);
    assert_eq!(events[0]["affected_workloads"], json!([own.id]));

    let (_, all) = fixture.harness.get("/api/events").await;
    for id in [&node, &visible, &hidden, &orphaned] {
        assert!(ids(&all).contains(&id.as_str()));
    }
    assert_eq!(all[0]["affected_workloads"], affected);
}
