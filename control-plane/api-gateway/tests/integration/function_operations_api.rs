use std::time::Duration;

use api_gateway::functions::{jobs, rotation, schedules};
use api_gateway::AppState;
use axum::http::{Method, StatusCode};
use chrono::Utc;
use entity::entities::{function_jobs, function_schedules};
use sea_orm::sea_query::Expr;
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::common::Harness;
use crate::functions_api::{base, create, deploy, online_node, stored};
use crate::support_a::scripted_full;
use crate::support_b::resource_group;

async fn deployed(harness: &Harness) -> (Uuid, String) {
    online_node(harness).await;
    let group = resource_group(harness).await;
    let (id, function) = create(harness, group, json!({})).await;
    deploy(harness, &function).await;
    (id, function)
}

async fn invocations(harness: &Harness, function: &str, expected: usize) -> Value {
    for _ in 0..50 {
        let (_, listed) = harness.get(&format!("{function}/invocations")).await;
        if listed.as_array().is_some_and(|rows| rows.len() >= expected) {
            return listed;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("the invocations were not stored");
}

async fn jobs_of(harness: &Harness, id: Uuid) -> Vec<function_jobs::Model> {
    function_jobs::Entity::find()
        .filter(function_jobs::Column::FunctionId.eq(id))
        .all(&harness.db)
        .await
        .unwrap()
}

async fn make_due(harness: &Harness, id: Uuid) {
    let past = Utc::now().naive_utc() - chrono::Duration::days(3650);
    function_jobs::Entity::update_many()
        .col_expr(function_jobs::Column::DueAt, Expr::value(past))
        .filter(function_jobs::Column::FunctionId.eq(id))
        .exec(&harness.db)
        .await
        .unwrap();
}

async fn run_claimed(state: &AppState, id: Uuid) -> usize {
    let claimed = jobs::claim(&state.db_conn, 1000).await.unwrap();
    let mine: Vec<_> = claimed
        .into_iter()
        .filter(|job| job.function_id == id)
        .collect();
    let count = mine.len();
    for job in mine {
        jobs::run(state, job).await.unwrap();
    }
    count
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn operation_routes_require_permissions() {
    let (harness, _) = scripted_full().await;
    let limited = harness.limited_token().await;
    let id = Uuid::new_v4();
    let function = format!("{}/{id}", base(id));
    let quota = format!("/api/resource-groups/{id}/function-quota");
    for (method, uri) in [
        (Method::GET, format!("{function}/invocations")),
        (Method::GET, format!("{function}/metrics")),
        (Method::GET, format!("{function}/jobs")),
        (Method::POST, format!("{function}/jobs")),
        (Method::DELETE, format!("{function}/jobs/{id}")),
        (Method::POST, format!("{function}/jobs/{id}/retry")),
        (Method::GET, format!("{function}/schedules")),
        (Method::POST, format!("{function}/schedules")),
        (Method::PUT, format!("{function}/schedules/{id}")),
        (Method::DELETE, format!("{function}/schedules/{id}")),
        (Method::GET, quota.clone()),
        (Method::PUT, quota),
    ] {
        let (status, _) = harness
            .send(method.clone(), &uri, Some(&limited), Some(json!({})))
            .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method} {uri}");
    }
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn invocations_are_kept_with_logs_and_counted() {
    let (harness, _) = scripted_full().await;
    let (_, function) = deployed(&harness).await;
    let invoke = format!("{function}/invoke");
    harness
        .post(&invoke, json!({ "path": "/ok?token=hidden" }))
        .await;
    harness.post(&invoke, json!({ "path": "/crash" })).await;

    let listed = invocations(&harness, &function, 2).await;
    assert_eq!(listed[0]["status_code"], 502);
    assert_eq!(listed[0]["error"], "the function failed");
    assert_eq!(listed[1]["path"], "/ok");
    assert_eq!(listed[1]["log"], "handler log\n");
    assert_eq!(listed[1]["source"], "test");
    let (_, failed) = harness
        .get(&format!("{function}/invocations?failed=true"))
        .await;
    assert_eq!(failed.as_array().unwrap().len(), 1);

    let (status, metrics) = harness.get(&format!("{function}/metrics?hours=1")).await;
    assert_eq!(status, StatusCode::OK, "{metrics}");
    assert_eq!(metrics["totals"]["invocations"], 2);
    assert_eq!(metrics["totals"]["errors"], 1);
    let series = metrics["series"].as_array().unwrap();
    assert_eq!(series.len(), 48);
    let counted: i64 = series
        .iter()
        .map(|point| point["invocations"].as_i64().unwrap())
        .sum();
    assert_eq!(counted, 2);
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn queued_jobs_run_once_and_failures_end_in_the_dead_letters() {
    let (harness, state) = scripted_full().await;
    let (id, function) = deployed(&harness).await;
    let queue = format!("{function}/jobs");
    let (status, queued) = harness
        .post(&queue, json!({ "path": "/ok", "body": "private" }))
        .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{queued}");
    assert!(!jobs_of(&harness, id).await[0]
        .request
        .to_string()
        .contains("private"));
    make_due(&harness, id).await;
    assert_eq!(run_claimed(&state, id).await, 1);
    assert!(jobs_of(&harness, id).await.is_empty());
    let listed = invocations(&harness, &function, 1).await;
    assert_eq!(listed[0]["source"], "async");
    assert_eq!(listed[0]["job_id"], queued["job_id"]);

    harness.post(&queue, json!({ "path": "/crash" })).await;
    for _ in 0..3 {
        make_due(&harness, id).await;
        assert_eq!(run_claimed(&state, id).await, 1);
        assert_eq!(run_claimed(&state, id).await, 0);
    }
    let dead = jobs_of(&harness, id).await.remove(0);
    assert_eq!(
        (dead.status.as_str(), dead.attempts),
        ("dead", 3),
        "{dead:?}"
    );
    let retry = format!("{queue}/{}/retry", dead.id);
    let (status, _) = harness.post(&retry, json!({})).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = harness.post(&retry, json!({})).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let job = format!("{queue}/{}", dead.id);
    let (status, _) = harness.admin(Method::DELETE, &job, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn one_function_cannot_take_all_job_slots() {
    let (harness, state) = scripted_full().await;
    let (id, function) = deployed(&harness).await;
    for _ in 0..10 {
        let (status, _) = harness.post(&format!("{function}/jobs"), json!({})).await;
        assert_eq!(status, StatusCode::ACCEPTED);
    }
    make_due(&harness, id).await;
    let mine = |claimed: Vec<function_jobs::Model>| {
        claimed.iter().filter(|job| job.function_id == id).count()
    };
    let first = jobs::claim(&state.db_conn, 1000).await.unwrap();
    assert_eq!(mine(first), 8);
    let second = jobs::claim(&state.db_conn, 1000).await.unwrap();
    assert_eq!(mine(second), 0);
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn a_due_schedule_fires_once_even_with_two_masters() {
    let (harness, _) = scripted_full().await;
    let (id, function) = deployed(&harness).await;
    let schedules = format!("{function}/schedules");
    let (status, _) = harness
        .post(&schedules, json!({ "expression": "every day" }))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let body = json!({ "expression": "0 3 * * *", "path": "/nightly", "body": "{}" });
    let (status, created) = harness.post(&schedules, body).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["path"], "/nightly");

    let past = Utc::now().naive_utc() - chrono::Duration::hours(1);
    function_schedules::Entity::update_many()
        .col_expr(function_schedules::Column::NextRunAt, Expr::value(past))
        .filter(function_schedules::Column::FunctionId.eq(id))
        .exec(&harness.db)
        .await
        .unwrap();
    let (first, second) = tokio::join!(
        schedules::enqueue_due(&harness.db),
        schedules::enqueue_due(&harness.db)
    );
    first.unwrap();
    second.unwrap();
    let queued = jobs_of(&harness, id).await;
    assert_eq!(queued.len(), 1);
    assert_eq!(queued[0].source, "schedule");
    let (_, listed) = harness.get(&schedules).await;
    assert!(listed[0]["last_run_at"].is_string());

    let schedule = format!("{schedules}/{}", created["id"].as_str().unwrap());
    let paused = json!({ "expression": "0 4 * * *", "enabled": false });
    let (status, updated) = harness.admin(Method::PUT, &schedule, Some(paused)).await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["next_run_at"], Value::Null);
    let (status, _) = harness.admin(Method::DELETE, &schedule, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn quotas_limit_the_reserved_memory_of_a_group() {
    let (harness, _) = scripted_full().await;
    let group = resource_group(&harness).await;
    let quota = format!("/api/resource-groups/{group}/function-quota");
    let limits = json!({ "max_functions": 2, "max_memory_mib": 1024 });
    let (status, _) = harness.admin(Method::PUT, &quota, Some(limits)).await;
    assert_eq!(status, StatusCode::OK);
    let (_, function) = create(&harness, group, json!({ "max_instances": 2 })).await;
    let second = json!({
        "name": "second", "runtime": "nodejs", "handler": "index.handler", "max_instances": 3
    });
    let (status, _) = harness.post(&base(group), second).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let larger = json!({ "handler": "index.handler", "max_instances": 5 });
    let (status, _) = harness.admin(Method::PUT, &function, Some(larger)).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (_, shown) = harness.get(&quota).await;
    assert_eq!(shown["used"], json!({ "functions": 1, "memory_mib": 512 }));
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn rotated_secrets_renew_the_function() {
    let (harness, state) = scripted_full().await;
    let group = resource_group(&harness).await;
    let vaults = format!("/api/resource-groups/{group}/vaults");
    let (_, vault) = harness.post(&vaults, json!({ "name": "main" })).await;
    let vault = vault["id"].as_str().unwrap();
    let secrets = format!("{vaults}/{vault}/secrets");
    let secret = |value: &str| json!({ "name": "KEY", "value": value, "expires_at": "2030-01-01" });
    harness.post(&secrets, secret("old")).await;
    let env = json!({ "env_vars": { "KEY": format!("vault://{vault}/KEY") } });
    let (id, function) = create(&harness, group, env).await;
    deploy(&harness, &function).await;

    let check = || async {
        rotation::check_all(&state, &mut Default::default())
            .await
            .unwrap();
        stored(&harness, id).await.revision_id
    };
    let before = stored(&harness, id).await.revision_id;
    assert_eq!(check().await, before);
    assert_eq!(check().await, before);
    let mut recorded = stored(&harness, id).await.secret_versions.unwrap();
    let versions = recorded.as_object_mut().unwrap();
    versions
        .values_mut()
        .for_each(|version| *version = json!(0));
    entity::entities::functions::Entity::update_many()
        .col_expr(
            entity::entities::functions::Column::SecretVersions,
            Expr::value(recorded),
        )
        .filter(entity::entities::functions::Column::Id.eq(id))
        .exec(&harness.db)
        .await
        .unwrap();
    let renewed = check().await;
    assert_ne!(renewed, before);
    assert_eq!(check().await, renewed);
}
