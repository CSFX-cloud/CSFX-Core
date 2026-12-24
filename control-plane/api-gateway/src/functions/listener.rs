use std::net::Ipv4Addr;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use axum::{
    body::{to_bytes, Body, HttpBody},
    extract::{Request, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json, Router,
};
use csfx_agent_api::functions::{COLD_START_HEADER, MAX_PAYLOAD_BYTES};
use entity::entities::{functions, ingress_routes};
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};
use serde_json::json;
use tokio::sync::{Semaphore, SemaphorePermit};
use uuid::Uuid;

use super::dispatch::{forwardable, Call};
use super::history::{self, Source};
use crate::{routes::ingress_auth::has_ingress_session, ttl_cache::TtlCache, AppState};

const TARGET_TTL: Duration = Duration::from_secs(5);
const BODY_TIMEOUT: Duration = Duration::from_secs(30);
const BYTES_PER_PERMIT: usize = 1024;
const BUFFER_PERMITS: usize = 256 * 1024;
const REQUEST_ID_HEADER: &str = "x-request-id";

static TARGETS: LazyLock<TtlCache<Arc<Target>>> = LazyLock::new(|| TtlCache::new(TARGET_TTL));
static BUFFER: Semaphore = Semaphore::const_new(BUFFER_PERMITS);

struct Target {
    function: functions::Model,
    auth_required: bool,
}

type Refusal = (StatusCode, &'static str);

pub fn router(state: AppState) -> Router {
    Router::new().fallback(serve).with_state(state)
}

pub async fn spawn(state: AppState) -> std::io::Result<()> {
    let Some(port) = super::invoker_port() else {
        tracing::info!("function invoker is not configured");
        return Ok(());
    };
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)).await?;
    tracing::info!(port, "function invoker started");
    tokio::spawn(async move {
        if let Err(error) = axum::serve(listener, router(state)).await {
            tracing::error!(error = %error, "function invoker stopped");
            std::process::exit(1);
        }
    });
    Ok(())
}

fn refuse(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "error": message }))).into_response()
}

fn requested_host(headers: &HeaderMap) -> Option<String> {
    let host = headers.get(header::HOST)?.to_str().ok()?;
    let host = host.split(':').next()?.to_ascii_lowercase();
    (!host.is_empty()).then_some(host)
}

async fn target_of(state: &AppState, host: &str) -> Result<Arc<Target>, Refusal> {
    if let Some(target) = TARGETS.get(host) {
        return Ok(target);
    }
    let found = ingress_routes::Entity::find()
        .filter(ingress_routes::Column::Hostname.eq(host))
        .filter(ingress_routes::Column::FunctionId.is_not_null())
        .find_also_related(functions::Entity)
        .one(&state.db_conn)
        .await
        .map_err(|error| {
            tracing::error!(error = %error, "function lookup failed");
            (StatusCode::INTERNAL_SERVER_ERROR, "internal error")
        })?;
    let Some((route, Some(function))) = found else {
        return Err((StatusCode::NOT_FOUND, "no function is served here"));
    };
    let target = Arc::new(Target {
        function,
        auth_required: route.auth_required,
    });
    TARGETS.insert(host, target.clone());
    Ok(target)
}

fn reserve_buffer(body: &Body) -> Result<SemaphorePermit<'static>, Refusal> {
    let announced = body.size_hint().upper().map_or(MAX_PAYLOAD_BYTES, |bytes| {
        usize::try_from(bytes).unwrap_or(usize::MAX)
    });
    if announced > MAX_PAYLOAD_BYTES {
        return Err((StatusCode::PAYLOAD_TOO_LARGE, "the request is too large"));
    }
    BUFFER
        .try_acquire_many((announced / BYTES_PER_PERMIT + 1) as u32)
        .map_err(|_| {
            (
                StatusCode::SERVICE_UNAVAILABLE,
                "too many requests in flight",
            )
        })
}

async fn read_call(request: Request) -> Result<Call, Refusal> {
    let (parts, body) = request.into_parts();
    let body = tokio::time::timeout(BODY_TIMEOUT, to_bytes(body, MAX_PAYLOAD_BYTES))
        .await
        .map_err(|_| (StatusCode::REQUEST_TIMEOUT, "the request body is overdue"))?
        .map_err(|_| (StatusCode::PAYLOAD_TOO_LARGE, "the request is too large"))?;
    let path_and_query = parts.uri.path_and_query().map_or("/", |uri| uri.as_str());
    Ok(Call {
        method: parts.method,
        path_and_query: path_and_query.to_string(),
        headers: parts.headers,
        body,
    })
}

async fn serve(State(state): State<AppState>, request: Request) -> Response {
    match handle(&state, request).await {
        Ok(response) => response,
        Err((status, message)) => refuse(status, message),
    }
}

async fn handle(state: &AppState, request: Request) -> Result<Response, Refusal> {
    let host =
        requested_host(request.headers()).ok_or((StatusCode::BAD_REQUEST, "missing host"))?;
    let target = target_of(state, &host).await?;
    if target.auth_required && !has_ingress_session(request.headers(), &host) {
        return Err((StatusCode::UNAUTHORIZED, "login required"));
    }
    let _buffer = reserve_buffer(request.body())?;
    let call = read_call(request).await?;
    Ok(invoke(state, &target.function, &call).await)
}

async fn invoke(state: &AppState, function: &functions::Model, call: &Call) -> Response {
    let request_id = Uuid::new_v4();
    let started = Instant::now();
    let invoked = history::invoke(state, function, call, request_id, Source::Http.into()).await;
    let cold_start = invoked
        .as_ref()
        .is_ok_and(|response| response.headers().contains_key(COLD_START_HEADER));
    let mut response = match invoked {
        Ok(reply) => client_response(reply),
        Err(error) => {
            tracing::warn!(function_id = %function.id, request_id = %request_id, error = ?error, "function invocation failed");
            refuse(error.status(), &error.to_string())
        }
    };
    tracing::info!(
        function_id = %function.id,
        request_id = %request_id,
        status = response.status().as_u16(),
        duration_ms = started.elapsed().as_millis() as u64,
        cold_start,
        "function invoked"
    );
    if let Ok(value) = HeaderValue::from_str(&request_id.to_string()) {
        response.headers_mut().insert(REQUEST_ID_HEADER, value);
    }
    response
}

fn client_response(reply: reqwest::Response) -> Response {
    let status = reply.status();
    let headers = forwardable(reply.headers());
    let mut response = Response::new(Body::from_stream(reply.bytes_stream()));
    *response.status_mut() = status;
    *response.headers_mut() = headers;
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_host_is_compared_without_port_and_case() {
        let mut headers = HeaderMap::new();
        assert_eq!(requested_host(&headers), None);
        headers.insert(header::HOST, "Api.Example.com:8011".parse().unwrap());
        assert_eq!(requested_host(&headers).unwrap(), "api.example.com");
    }

    #[test]
    fn oversized_requests_are_refused_before_reading() {
        assert!(reserve_buffer(&Body::from("small")).is_ok());
        let large = Body::from(vec![0; MAX_PAYLOAD_BYTES + 1]);
        assert_eq!(
            reserve_buffer(&large).unwrap_err().0,
            StatusCode::PAYLOAD_TOO_LARGE
        );
    }
}
