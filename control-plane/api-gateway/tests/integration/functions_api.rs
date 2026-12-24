use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use base64::{engine::general_purpose::STANDARD, Engine};
use entity::entities::functions;
use http_body_util::BodyExt;
use sea_orm::{EntityTrait, Set};
use serde_json::{json, Value};
use tower::ServiceExt;
use uuid::Uuid;

use crate::common::Harness;
use crate::fake_functions::registered;
use crate::ingress_api::insert_gateway;
use crate::support_a::{insert_agent, insert_workload, scripted_full, update_agent, WorkloadSpec};
use crate::support_b::resource_group;

const CODE: &[u8] = b"PK\x03\x04code";

pub async fn online_node(harness: &Harness) {
    let agent = insert_agent(&harness.db, "worker", "Online").await;
    update_agent(&harness.db, agent, |active| active.kvm_capable = Set(true)).await;
}

pub fn base(group: Uuid) -> String {
    format!("/api/resource-groups/{group}/functions")
}

pub async fn create(harness: &Harness, group: Uuid, extra: Value) -> (Uuid, String) {
    let mut body = json!({ "name": "api", "runtime": "nodejs", "handler": "index.handler" });
    for (name, value) in extra.as_object().unwrap() {
        body[name] = value.clone();
    }
    let (status, created) = harness.post(&base(group), body).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let id = created["id"].as_str().unwrap().parse().unwrap();
    (id, format!("{}/{id}", base(group)))
}

pub async fn deploy(harness: &Harness, function: &str) -> Value {
    let code = json!({ "code_base64": STANDARD.encode(CODE) });
    let (status, deployed) = harness.post(&format!("{function}/versions"), code).await;
    assert_eq!(status, StatusCode::CREATED, "{deployed}");
    deployed["current_version_id"].clone()
}

pub async fn stored(harness: &Harness, id: Uuid) -> functions::Model {
    functions::Entity::find_by_id(id)
        .one(&harness.db)
        .await
        .unwrap()
        .unwrap()
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn function_routes_require_permissions() {
    let (harness, _) = scripted_full().await;
    let limited = harness.limited_token().await;
    let id = Uuid::new_v4();
    let function = format!("{}/{id}", base(id));
    for (method, uri) in [
        (Method::GET, base(id)),
        (Method::POST, base(id)),
        (Method::PUT, function.clone()),
        (Method::DELETE, function.clone()),
        (Method::POST, format!("{function}/versions")),
        (Method::POST, format!("{function}/versions/{id}/promote")),
        (Method::GET, format!("{function}/versions/{id}/source")),
        (Method::POST, format!("{function}/invoke")),
    ] {
        let (status, _) = harness
            .send(method.clone(), &uri, Some(&limited), Some(json!({})))
            .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method} {uri}");
    }
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn functions_are_deployed_invoked_and_rolled_back() {
    let (harness, _) = scripted_full().await;
    online_node(&harness).await;
    let group = resource_group(&harness).await;
    let env = json!({ "env_vars": { "MODE": "secret-value" }, "max_instances": 3 });
    let (id, function) = create(&harness, group, env).await;

    let invoke = format!("{function}/invoke");
    let (status, _) = harness.post(&invoke, json!({})).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let first = deploy(&harness, &function).await;
    let call = json!({ "method": "PUT", "path": "/items?a=1", "body": "hello" });
    let (status, reply) = harness.post(&invoke, call).await;
    assert_eq!(status, StatusCode::OK, "{reply}");
    assert_eq!(reply["status"], 201);
    assert_eq!(reply["logs"], "handler log\n");
    let seen: Value = serde_json::from_str(reply["body"].as_str().unwrap()).unwrap();
    assert_eq!(seen["path"], "/items?a=1");
    assert_eq!(seen["method"], "PUT");
    assert_eq!(seen["body"], "hello");
    assert_eq!(seen["limit"], "3");

    let deployed = stored(&harness, id).await;
    let spec = registered(deployed.revision_id).unwrap();
    assert_eq!(spec["code_base64"], STANDARD.encode(CODE));
    assert_eq!(spec["env"]["MODE"], "secret-value");
    assert_eq!(spec["env"]["CSFX_FUNCTION_HANDLER"], "index.handler");

    let second = deploy(&harness, &function).await;
    assert_ne!(first, second);
    let promote = format!("{function}/versions/{}/promote", first.as_str().unwrap());
    let (status, promoted) = harness.post(&promote, json!({})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(promoted["current_version_id"], first);
    assert_ne!(stored(&harness, id).await.revision_id, deployed.revision_id);
    let (_, versions) = harness.get(&format!("{function}/versions")).await;
    assert_eq!(versions[0]["number"], 2);
    assert_eq!(versions[1]["active"], true);
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn stored_values_stay_masked_and_survive_updates() {
    let (harness, _) = scripted_full().await;
    let group = resource_group(&harness).await;
    let env = json!({ "env_vars": { "TOKEN": "plain-token" } });
    let (id, function) = create(&harness, group, env).await;
    let (_, shown) = harness.get(&function).await;
    assert_eq!(shown["env_vars"]["TOKEN"], "********");
    assert!(!stored(&harness, id)
        .await
        .env_vars
        .to_string()
        .contains("plain-token"));

    let update = json!({
        "handler": "index.handler",
        "memory_mib": 512,
        "env_vars": { "TOKEN": "********", "NEW": "x" }
    });
    let (status, updated) = harness.admin(Method::PUT, &function, Some(update)).await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    let sealed = stored(&harness, id).await.env_vars;
    let context = shared::env_secrets::function_env(id);
    let env = shared::env_secrets::open_map(&sealed, &context).unwrap();
    assert_eq!(env["TOKEN"], "plain-token");
    assert_eq!(env["NEW"], "x");
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn vault_secrets_reach_the_function_but_not_other_groups() {
    let (harness, _) = scripted_full().await;
    online_node(&harness).await;
    let group = resource_group(&harness).await;
    let vaults = format!("/api/resource-groups/{group}/vaults");
    let (_, vault) = harness.post(&vaults, json!({ "name": "main" })).await;
    let vault = vault["id"].as_str().unwrap();
    let secret = json!({ "name": "KEY", "value": "from-vault", "expires_at": "2030-01-01" });
    let (status, _) = harness
        .post(&format!("{vaults}/{vault}/secrets"), secret)
        .await;
    assert_eq!(status, StatusCode::CREATED);

    let env = json!({ "env_vars": { "KEY": format!("vault://{vault}/KEY") } });
    let (id, function) = create(&harness, group, env.clone()).await;
    deploy(&harness, &function).await;
    let (status, _) = harness.post(&format!("{function}/invoke"), json!({})).await;
    assert_eq!(status, StatusCode::OK);
    let revision = stored(&harness, id).await.revision_id;
    assert_eq!(registered(revision).unwrap()["env"]["KEY"], "from-vault");

    let other = resource_group(&harness).await;
    let mut foreign = json!({ "name": "spy", "runtime": "nodejs", "handler": "index.handler" });
    foreign["env_vars"] = env["env_vars"].clone();
    let (status, _) = harness.post(&base(other), foreign).await;
    assert!(status.is_client_error());
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn foreign_images_are_not_deployed() {
    let (harness, _) = scripted_full().await;
    let group = resource_group(&harness).await;
    let body = json!({ "name": "custom", "runtime": "image" });
    let (_, created) = harness.post(&base(group), body).await;
    let versions = format!(
        "{}/{}/versions",
        base(group),
        created["id"].as_str().unwrap()
    );
    let foreign = Uuid::new_v4().simple();
    for image in [
        "sites.csfx.invalid/abc:1".to_string(),
        format!("registry.test/rg-{foreign}/main/app:1"),
    ] {
        let (status, _) = harness.post(&versions, json!({ "image": image })).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{image}");
    }
    let (status, _) = harness
        .post(&versions, json!({ "image": "ghcr.io/org/app:1" }))
        .await;
    assert_eq!(status, StatusCode::CREATED);
}

async fn publish(
    harness: &Harness,
    group: Uuid,
    target: Value,
    auth: bool,
) -> (StatusCode, String) {
    let workload = WorkloadSpec::new(group, None, "running");
    let workload = insert_workload(&harness.db, workload).await;
    let gateway = insert_gateway(&harness.db, group, workload.id).await;
    let hostname = format!("{}.example.com", Uuid::new_v4().simple());
    let mut route = json!({
        "hostname": hostname, "gateway_id": gateway.id, "auth_required": auth
    });
    for (name, value) in target.as_object().unwrap() {
        route[name] = value.clone();
    }
    let uri = format!("/api/resource-groups/{group}/ingress");
    let (status, _) = harness.post(&uri, route).await;
    if status.is_success() {
        let targets = api_gateway::ingress_sync::load_targets(&harness.db, gateway.id)
            .await
            .unwrap();
        assert_eq!(targets[0].hostname, hostname);
        assert_eq!(targets[0].backends, ["http://10.1.2.3:8011"]);
    }
    (status, hostname)
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn published_functions_answer_on_their_hostname() {
    let (harness, state) = scripted_full().await;
    std::env::set_var("CSFX_FUNCTION_INVOKER_URL", "http://10.1.2.3:8011");
    online_node(&harness).await;
    let group = resource_group(&harness).await;
    let (id, function) = create(&harness, group, json!({})).await;
    deploy(&harness, &function).await;
    let target = json!({ "function_id": id });
    let (status, open) = publish(&harness, group, target.clone(), false).await;
    assert_eq!(status, StatusCode::CREATED);
    let (_, protected) = publish(&harness, group, target, true).await;
    let (status, _) = publish(&harness, group, json!({}), false).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let foreign = resource_group(&harness).await;
    let (status, _) = publish(&harness, foreign, json!({ "function_id": id }), false).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let invoker = api_gateway::functions::listener::router(state);
    let call = |host: &str, path: &str| {
        let request = Request::builder()
            .method(Method::POST)
            .uri(path)
            .header("host", host)
            .header("x-csfx-function-outcome", "completed")
            .body(Body::from("ping"))
            .unwrap();
        invoker.clone().oneshot(request)
    };
    let response = call(&open, "/a?b=c").await.unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    assert_eq!(response.headers()["x-own"], "kept");
    assert!(response.headers().contains_key("x-request-id"));
    let internal = |name: &str| name.starts_with("x-csfx-");
    assert!(!response
        .headers()
        .keys()
        .any(|name| internal(name.as_str())));
    let body = response.into_body().collect().await.unwrap().to_bytes();
    let seen: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(seen["path"], "/a?b=c");
    assert_eq!(seen["body"], "ping");
    assert_eq!(seen["forged"], false);

    for (host, path, expected) in [
        (protected.as_str(), "/", StatusCode::UNAUTHORIZED),
        ("unknown.example.com", "/", StatusCode::NOT_FOUND),
        (open.as_str(), "/crash", StatusCode::BAD_GATEWAY),
        (open.as_str(), "/busy", StatusCode::TOO_MANY_REQUESTS),
        (open.as_str(), "/full", StatusCode::SERVICE_UNAVAILABLE),
        (open.as_str(), "/slow", StatusCode::GATEWAY_TIMEOUT),
    ] {
        assert_eq!(call(host, path).await.unwrap().status(), expected, "{path}");
    }
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn code_is_written_and_edited_in_place() {
    let (harness, _) = scripted_full().await;
    let group = resource_group(&harness).await;
    let (_, function) = create(&harness, group, json!({})).await;
    let versions = format!("{function}/versions");
    let edit = |base: &Value, files: Value, removed: Value| json!({ "source": { "base_version_id": base, "files": files, "removed": removed } });
    let file = |path: &str, content: &str| json!({ "path": path, "content": content });

    let files = json!([file("index.js", "one"), file("lib/a.js", "helper")]);
    let (status, first) = harness
        .post(&versions, edit(&Value::Null, files, json!([])))
        .await;
    assert_eq!(status, StatusCode::CREATED, "{first}");
    let first = first["current_version_id"].clone();
    let change = edit(
        &first,
        json!([file("index.js", "two")]),
        json!(["lib/a.js"]),
    );
    let (status, second) = harness.post(&versions, change.clone()).await;
    assert_eq!(status, StatusCode::CREATED, "{second}");
    let (status, _) = harness.post(&versions, change).await;
    assert_eq!(status, StatusCode::CONFLICT);

    let shown = |version: Value| {
        let uri = format!("{versions}/{}/source", version.as_str().unwrap());
        let harness = &harness;
        async move { harness.get(&uri).await }
    };
    let (status, source) = shown(second["current_version_id"].clone()).await;
    assert_eq!(status, StatusCode::OK, "{source}");
    assert_eq!(source["files"], json!([file("index.js", "two")]));
    let (_, original) = shown(first).await;
    assert_eq!(original["files"].as_array().unwrap().len(), 2);

    let latest = second["current_version_id"].clone();
    let unsafe_path = edit(&latest, json!([file("../x.js", "x")]), json!([]));
    let (status, _) = harness.post(&versions, unsafe_path).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}
