use std::collections::HashMap;
use std::sync::Mutex;

use axum::body::Bytes;
use axum::extract::Path;
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, post, put};
use axum::{Json, Router};
use base64::{engine::general_purpose::STANDARD, Engine};
use csfx_agent_api::functions::{Outcome, LOG_HEADER, MAX_INSTANCES_HEADER, OUTCOME_HEADER};
use serde_json::{json, Value};
use uuid::Uuid;

static SPECS: Mutex<Option<HashMap<Uuid, Value>>> = Mutex::new(None);

pub fn registered(revision: Uuid) -> Option<Value> {
    SPECS.lock().unwrap().as_ref()?.get(&revision).cloned()
}

fn reply(status: StatusCode, outcome: Outcome, body: Value) -> Response {
    let headers = [
        (OUTCOME_HEADER, outcome.as_str().to_string()),
        (LOG_HEADER, STANDARD.encode("handler log\n")),
        ("x-own", "kept".to_string()),
    ];
    (status, headers, Json(body)).into_response()
}

async fn register(Path(revision): Path<Uuid>, Json(spec): Json<Value>) -> StatusCode {
    SPECS
        .lock()
        .unwrap()
        .get_or_insert_default()
        .insert(revision, spec);
    StatusCode::NO_CONTENT
}

async fn invoke(
    Path(params): Path<Vec<(String, String)>>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let revision: Uuid = params[0].1.parse().unwrap();
    if registered(revision).is_none() {
        return reply(
            StatusCode::SERVICE_UNAVAILABLE,
            Outcome::Unregistered,
            json!(null),
        );
    }
    let path = uri.path_and_query().unwrap().as_str();
    let path = path.split_once("/invoke").unwrap().1;
    let outcome = match path {
        "/crash" => Outcome::Failed,
        "/busy" => Outcome::InstanceLimit,
        "/full" => Outcome::NodeCapacity,
        "/slow" => Outcome::TimedOut,
        _ => {
            let seen = json!({
                "method": method.as_str(),
                "path": path,
                "body": String::from_utf8_lossy(&body),
                "forged": headers.get(OUTCOME_HEADER).is_some(),
                "limit": headers[MAX_INSTANCES_HEADER].to_str().unwrap(),
            });
            return reply(StatusCode::CREATED, Outcome::Completed, seen);
        }
    };
    reply(StatusCode::SERVICE_UNAVAILABLE, outcome, json!(null))
}

pub fn router() -> Router {
    Router::new()
        .route("/functions/{id}", put(register))
        .route("/functions/{id}/warm", post(|| async { StatusCode::OK }))
        .route("/functions/{id}/invoke/", any(invoke))
        .route("/functions/{id}/invoke/{*path}", any(invoke))
}
