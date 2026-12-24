use axum::{
    body::Body,
    extract::{DefaultBodyLimit, Path, Request, State},
    http::{HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::{any, post, put},
    Json, Router,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use csfx_agent_api::functions::{
    ticket_scope, FunctionSpec, Outcome, WarmRequest, COLD_START_HEADER, INSTANCES_HEADER,
    LOG_HEADER, MAX_CODE_BYTES, MAX_INSTANCES_HEADER, MAX_PAYLOAD_BYTES, OUTCOME_HEADER,
};
use tracing::error;
use uuid::Uuid;

use super::payload::Invocation;
use super::pool::{Rejection, Served};
use crate::server::{authorize, ServerState};

const MAX_SPEC_BYTES: usize = MAX_CODE_BYTES * 2;
const INVOKE_SEGMENT: &str = "/invoke";

type Refusal = (StatusCode, String);

pub fn router() -> Router<ServerState> {
    Router::new()
        .route(
            "/functions/{version_id}",
            put(register).layer(DefaultBodyLimit::max(MAX_SPEC_BYTES)),
        )
        .route("/functions/{version_id}/warm", post(warm))
        .route("/functions/{version_id}/invoke/{*path}", any(invoke))
        .route("/functions/{version_id}/invoke/", any(invoke))
}

async fn register(
    State(state): State<ServerState>,
    Path(version): Path<Uuid>,
    headers: HeaderMap,
    Json(spec): Json<FunctionSpec>,
) -> Result<StatusCode, Refusal> {
    authorize(&state, &headers, &ticket_scope(version))?;
    state.functions.register(version, spec);
    Ok(StatusCode::NO_CONTENT)
}

async fn warm(
    State(state): State<ServerState>,
    Path(version): Path<Uuid>,
    headers: HeaderMap,
    Json(request): Json<WarmRequest>,
) -> Result<Response, Refusal> {
    authorize(&state, &headers, &ticket_scope(version))?;
    let warmed = state.functions.keep_warm(version, request.instances).await;
    Ok(match warmed {
        Ok(()) => outcome_response(StatusCode::OK, Outcome::Completed),
        Err(rejection) => rejected(&rejection),
    })
}

async fn invoke(
    State(state): State<ServerState>,
    Path(params): Path<Vec<(String, String)>>,
    request: Request,
) -> Result<Response, Refusal> {
    let version = params
        .first()
        .and_then(|(_, value)| Uuid::parse_str(value).ok())
        .ok_or((StatusCode::BAD_REQUEST, "invalid version id".to_string()))?;
    authorize(&state, request.headers(), &ticket_scope(version))?;
    let max_instances = request
        .headers()
        .get(MAX_INSTANCES_HEADER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse().ok())
        .ok_or((
            StatusCode::BAD_REQUEST,
            "missing instance limit".to_string(),
        ))?;
    let invocation = read_invocation(request).await?;
    let functions = state.functions.clone();
    let served =
        tokio::spawn(async move { functions.invoke(version, max_instances, invocation).await })
            .await
            .map_err(|e| {
                error!(version = %version, error = %e, "Function invocation task failed");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "invocation failed".to_string(),
                )
            })?;
    Ok(match served {
        Ok(served) => completed(served),
        Err(rejection) => rejected(&rejection),
    })
}

fn function_path(path_and_query: &str) -> String {
    path_and_query
        .split_once(INVOKE_SEGMENT)
        .map_or("/", |(_, rest)| rest)
        .to_string()
}

async fn read_invocation(request: Request) -> Result<Invocation, Refusal> {
    let (parts, body) = request.into_parts();
    let body = axum::body::to_bytes(body, MAX_PAYLOAD_BYTES)
        .await
        .map_err(|e| (StatusCode::PAYLOAD_TOO_LARGE, e.to_string()))?;
    let path_and_query = parts.uri.path_and_query().map_or("/", |uri| uri.as_str());
    Ok(Invocation {
        method: parts.method,
        path_and_query: function_path(path_and_query),
        headers: parts.headers,
        body,
    })
}

fn completed(served: Served) -> Response {
    let mut response = outcome_response(served.reply.status, Outcome::Completed);
    response.headers_mut().extend(served.reply.headers);
    if served.cold_start {
        response
            .headers_mut()
            .insert(COLD_START_HEADER, HeaderValue::from_static("true"));
    }
    attach_log(&mut response, &served.reply.log);
    *response.body_mut() = Body::from(served.reply.body);
    response
}

fn rejected(rejection: &Rejection) -> Response {
    let mut response = outcome_response(StatusCode::SERVICE_UNAVAILABLE, rejection.outcome);
    response
        .headers_mut()
        .insert(INSTANCES_HEADER, HeaderValue::from(rejection.instances));
    attach_log(&mut response, &rejection.log);
    response
}

fn attach_log(response: &mut Response, log: &[u8]) {
    if let Ok(log) = STANDARD.encode(log).parse() {
        response.headers_mut().insert(LOG_HEADER, log);
    }
}

fn outcome_response(status: StatusCode, outcome: Outcome) -> Response {
    let mut response = status.into_response();
    response
        .headers_mut()
        .insert(OUTCOME_HEADER, HeaderValue::from_static(outcome.as_str()));
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_function_sees_its_own_path_unchanged() {
        let id = Uuid::nil();
        for path in ["/", "/a%20b/c?x=1&y=%2F", "/invoke/again"] {
            assert_eq!(
                function_path(&format!("/functions/{id}/invoke{path}")),
                path
            );
        }
    }

    #[test]
    fn rejections_report_the_running_instances() {
        let response = rejected(&Rejection {
            outcome: Outcome::NodeCapacity,
            instances: 3,
            log: b"trace".to_vec(),
        });
        assert_eq!(response.headers()[OUTCOME_HEADER], "node_capacity");
        assert_eq!(response.headers()[INSTANCES_HEADER], "3");
    }
}
