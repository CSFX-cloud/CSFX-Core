use api_gateway::client_certificate::ClientCertificate;
use axum::{
    body::Body,
    http::{Method, Request, StatusCode},
};
use entity::entities::{function_versions, functions, workloads};
use sea_orm::{ActiveModelTrait, ActiveValue::Set, IntoActiveModel};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;
use tower::ServiceExt;
use uuid::Uuid;

use crate::common::Harness;
use crate::support_a::{insert_agent, insert_api_key, insert_workload, update_agent, WorkloadSpec};
use crate::support_b::{builder_calls, full_harness, resource_group};

const TOKEN_URI: &str = "/api/agents/self/registry-token";
const FUNCTIONS_COVERING_EVERY_NODE: usize = 60;
const NODE_CACHE_EXPIRY: Duration = Duration::from_secs(6);

async fn agent_with_key(harness: &Harness) -> (Uuid, String) {
    let agent = insert_agent(&harness.db, "worker", "Online").await;
    let key = insert_api_key(&harness.db, agent.id).await;
    (agent.id, key)
}

async fn workload_with_image(
    harness: &Harness,
    group: Uuid,
    agent: Uuid,
    image: &str,
) -> workloads::Model {
    let spec = WorkloadSpec::new(group, Some(agent), "running");
    let mut workload = insert_workload(&harness.db, spec).await.into_active_model();
    workload.image = Set(image.to_string());
    workload.update(&harness.db).await.unwrap()
}

fn token_request(key: &str, repository: &str) -> Request<Body> {
    Request::builder()
        .method(Method::POST)
        .uri(TOKEN_URI)
        .header("content-type", "application/json")
        .header("X-API-Key", key)
        .body(Body::from(json!({ "repository": repository }).to_string()))
        .unwrap()
}

async fn token_status(harness: &Harness, key: &str, repository: &str) -> StatusCode {
    let request = token_request(key, repository);
    harness.app.clone().oneshot(request).await.unwrap().status()
}

fn group_repository(group: Uuid) -> String {
    format!("rg-{}/main/{}", group.simple(), Uuid::new_v4().simple())
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn agents_only_get_tokens_for_images_they_run() {
    let harness = full_harness().await;
    let group = resource_group(&harness).await;
    let (_, key_a) = agent_with_key(&harness).await;
    let (agent_b, key_b) = agent_with_key(&harness).await;
    let repository = group_repository(group);
    for image in [
        format!("sites.csfx.invalid/{repository}:1"),
        format!("10.0.0.5:5060/{repository}:1"),
    ] {
        let workload = workload_with_image(&harness, group, agent_b, &image).await;
        assert_eq!(
            token_status(&harness, &key_b, &repository).await,
            StatusCode::OK,
            "{image}"
        );
        assert_eq!(
            token_status(&harness, &key_a, &repository).await,
            StatusCode::NOT_FOUND
        );
        let parent = repository.rsplit_once('/').unwrap().0;
        for other in [parent, "", "%"] {
            assert_eq!(
                token_status(&harness, &key_b, other).await,
                StatusCode::NOT_FOUND,
                "{other}"
            );
        }
        let mut stopped = workload.into_active_model();
        stopped.desired_state = Set("stopped".to_string());
        stopped.update(&harness.db).await.unwrap();
        assert_eq!(
            token_status(&harness, &key_b, &repository).await,
            StatusCode::NOT_FOUND
        );
    }
    assert!(builder_calls()
        .iter()
        .any(|(path, body)| path == "/internal/registries/pull-token"
            && body["repository"] == repository.as_str()));
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn a_reassigned_workload_moves_the_access_at_once() {
    let harness = full_harness().await;
    let group = resource_group(&harness).await;
    let (agent_a, key_a) = agent_with_key(&harness).await;
    let (agent_b, key_b) = agent_with_key(&harness).await;
    let repository = Uuid::new_v4().to_string();
    let image = format!("sites.csfx.invalid/{repository}:12345678");
    let workload = workload_with_image(&harness, group, agent_a, &image).await;
    assert_eq!(
        token_status(&harness, &key_a, &repository).await,
        StatusCode::OK
    );
    let mut workload = workload.into_active_model();
    workload.assigned_agent_id = Set(Some(agent_b));
    workload.update(&harness.db).await.unwrap();
    assert_eq!(
        token_status(&harness, &key_b, &repository).await,
        StatusCode::OK
    );
    assert_eq!(
        token_status(&harness, &key_a, &repository).await,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn a_certificate_of_someone_else_gets_no_token() {
    let harness = full_harness().await;
    let group = resource_group(&harness).await;
    let (agent, key) = agent_with_key(&harness).await;
    let repository = group_repository(group);
    workload_with_image(&harness, group, agent, &format!("h:1/{repository}:1")).await;
    let foreign = rcgen::generate_simple_self_signed(vec!["agent".to_string()]).unwrap();
    let mut request = token_request(&key, &repository);
    let leaf = Arc::new(foreign.cert.der().clone());
    request
        .extensions_mut()
        .insert(ClientCertificate(Some(leaf)));
    let response = harness.app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

async fn insert_function(harness: &Harness, group: Uuid, image: &str) {
    let now = chrono::Utc::now().naive_utc();
    let id = Uuid::new_v4();
    functions::ActiveModel {
        id: Set(id),
        resource_group_id: Set(group),
        name: Set(format!("fn-{}", id.simple())),
        runtime: Set("image".to_string()),
        handler: Set(None),
        memory_mib: Set(128),
        timeout_seconds: Set(5),
        min_instances: Set(0),
        max_instances: Set(1),
        env_vars: Set(json!({})),
        current_version_id: Set(None),
        revision_id: Set(Uuid::new_v4()),
        secret_versions: Set(None),
        created_at: Set(now),
        updated_at: Set(now),
    }
    .insert(&harness.db)
    .await
    .unwrap();
    function_versions::ActiveModel {
        id: Set(Uuid::new_v4()),
        function_id: Set(id),
        number: Set(1),
        image: Set(image.to_string()),
        code: Set(None),
        size_bytes: Set(0),
        created_at: Set(now),
    }
    .insert(&harness.db)
    .await
    .unwrap();
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn function_images_are_only_open_to_nodes_that_can_run_them() {
    let harness = full_harness().await;
    let group = resource_group(&harness).await;
    let repository = group_repository(group);
    insert_function(
        &harness,
        group,
        &format!("sites.csfx.invalid/{repository}:1"),
    )
    .await;
    let (_, without_kvm) = agent_with_key(&harness).await;
    assert_eq!(
        token_status(&harness, &without_kvm, &repository).await,
        StatusCode::NOT_FOUND
    );

    let node = insert_agent(&harness.db, "worker", "Online").await;
    let node = update_agent(&harness.db, node, |agent| agent.kvm_capable = Set(true)).await;
    let node_key = insert_api_key(&harness.db, node.id).await;
    let image = format!("sites.csfx.invalid/{repository}:2");
    for _ in 0..FUNCTIONS_COVERING_EVERY_NODE {
        insert_function(&harness, group, &image).await;
    }
    tokio::time::sleep(NODE_CACHE_EXPIRY).await;
    assert_eq!(
        token_status(&harness, &node_key, &repository).await,
        StatusCode::OK
    );
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn docker_logins_and_build_callbacks_reach_the_site_builder() {
    let harness = full_harness().await;
    let id = Uuid::new_v4();
    let calls = [
        (Method::GET, "/api/registry/token?service=x".to_string()),
        (Method::POST, format!("/api/callbacks/{id}/complete")),
    ];
    for (method, uri) in calls {
        let (status, _) = harness.send(method, &uri, None, None::<Value>).await;
        assert_eq!(status, StatusCode::OK, "{uri}");
    }
    let paths: Vec<String> = builder_calls().into_iter().map(|(path, _)| path).collect();
    assert!(paths.contains(&"/registry/token".to_string()));
    assert!(paths.contains(&format!("/callbacks/{id}/complete")));
    let internal = "/api/callbacks/../internal/builds";
    harness
        .send(Method::POST, internal, None, Some(json!({ "marker": id })))
        .await;
    assert!(!builder_calls()
        .iter()
        .any(|(_, body)| body["marker"] == json!(id)));
}
