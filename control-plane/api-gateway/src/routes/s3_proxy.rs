use axum::{
    body::Body,
    extract::{OriginalUri, Path, Request, State},
    http::{
        header::{AUTHORIZATION, CONTENT_DISPOSITION, COOKIE, HOST},
        HeaderMap, HeaderValue, Method, StatusCode,
    },
    middleware::{map_response, Next},
    response::{IntoResponse, Json, Response},
    routing::any,
    Router,
};
use entity::entities::{agents, buckets, garage_nodes};
use percent_encoding::percent_decode_str;
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{LazyLock, OnceLock};
use std::time::Duration;
use tower::ServiceExt;

use crate::dns_sync;
use crate::security_headers::mark_untrusted;
use crate::service_client::reject_traversal;
use crate::ttl_cache::TtlCache;
use crate::AppState;

const S3_PORT: u16 = 3900;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const READ_TIMEOUT: Duration = Duration::from_secs(60);
const POOL_IDLE_TIMEOUT: Duration = Duration::from_secs(90);
const BUCKET_CACHE_TTL: Duration = Duration::from_secs(30);
const NODE_CACHE_TTL: Duration = Duration::from_secs(5);
const NODE_CACHE_KEY: &str = "up";
const CREDENTIAL_PARAMETER: &str = "X-Amz-Credential";

type ProxyError = (StatusCode, Json<serde_json::Value>);

#[derive(Clone)]
struct BucketAccess {
    exposure: String,
    master_key_id: Option<String>,
}

static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
static BUCKET_ACCESS: LazyLock<TtlCache<BucketAccess>> =
    LazyLock::new(|| TtlCache::new(BUCKET_CACHE_TTL));
static NODE_HOSTS: LazyLock<TtlCache<Vec<String>>> =
    LazyLock::new(|| TtlCache::new(NODE_CACHE_TTL));
static NEXT_NODE: AtomicUsize = AtomicUsize::new(0);

fn client() -> &'static reqwest::Client {
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .read_timeout(READ_TIMEOUT)
            .pool_idle_timeout(POOL_IDLE_TIMEOUT)
            .build()
            .expect("failed to build s3 proxy client")
    })
}

fn error(status: StatusCode, message: &str) -> ProxyError {
    (status, Json(json!({ "error": message })))
}

fn database_error(e: sea_orm::DbErr) -> ProxyError {
    tracing::error!(error = %e, "s3 proxy database query failed");
    error(StatusCode::INTERNAL_SERVER_ERROR, "internal error")
}

fn bad_gateway(e: &reqwest::Error) -> ProxyError {
    tracing::warn!(error = %e, "failed to reach garage node");
    error(StatusCode::BAD_GATEWAY, "storage node unreachable")
}

fn rotation(len: usize, start: usize) -> impl Iterator<Item = usize> {
    (0..len).map(move |offset| start.wrapping_add(offset) % len)
}

async fn bucket_access(state: &AppState, global_alias: &str) -> Result<BucketAccess, ProxyError> {
    if let Some(access) = BUCKET_ACCESS.get(global_alias) {
        return Ok(access);
    }
    let bucket = buckets::Entity::find()
        .filter(buckets::Column::GlobalAlias.eq(global_alias))
        .one(&state.db_conn)
        .await
        .map_err(database_error)?
        .ok_or_else(|| error(StatusCode::NOT_FOUND, "bucket not found"))?;
    let access = BucketAccess {
        exposure: bucket.exposure,
        master_key_id: bucket.master_key_id,
    };
    BUCKET_ACCESS.insert(global_alias, access.clone());
    Ok(access)
}

fn is_console_presigned(
    method: &Method,
    headers: &HeaderMap,
    path_and_query: &str,
    master_key_id: Option<&str>,
) -> bool {
    if !matches!(*method, Method::GET | Method::PUT) || headers.contains_key(AUTHORIZATION) {
        return false;
    }
    let query = path_and_query
        .split_once('?')
        .map_or("", |(_, query)| query);
    let mut credentials = query
        .split('&')
        .filter_map(|parameter| parameter.split_once('='))
        .filter(|(name, _)| {
            percent_decode_str(name)
                .decode_utf8_lossy()
                .eq_ignore_ascii_case(CREDENTIAL_PARAMETER)
        });
    let (Some((_, credential)), None) = (credentials.next(), credentials.next()) else {
        return false;
    };
    let access_key_id = credential
        .split(['/', '%'])
        .next()
        .filter(|id| !id.is_empty());
    access_key_id.is_some() && access_key_id == master_key_id
}

async fn node_host(state: &AppState, node: garage_nodes::Model) -> Option<String> {
    let Some(agent_id) = node.agent_id else {
        return Some(
            std::env::var("GARAGE_INTERNAL_HOST").unwrap_or_else(|_| "garage".to_string()),
        );
    };
    let agent = agents::Entity::find_by_id(agent_id)
        .one(&state.db_conn)
        .await
        .ok()
        .flatten()?;
    agent.wg_tunnel_ip
}

async fn healthy_hosts(state: &AppState) -> Result<Vec<String>, ProxyError> {
    if let Some(hosts) = NODE_HOSTS.get(NODE_CACHE_KEY) {
        return Ok(hosts);
    }
    let nodes = garage_nodes::Entity::find()
        .filter(garage_nodes::Column::Status.eq("up"))
        .all(&state.db_conn)
        .await
        .map_err(database_error)?;
    let mut hosts = Vec::with_capacity(nodes.len());
    for node in nodes {
        hosts.extend(node_host(state, node).await);
    }
    if hosts.is_empty() {
        return Err(error(
            StatusCode::SERVICE_UNAVAILABLE,
            "no garage node available",
        ));
    }
    NODE_HOSTS.insert(NODE_CACHE_KEY, hosts.clone());
    Ok(hosts)
}

async fn send_to_host(
    host: &str,
    raw_path_and_query: &str,
    method: &reqwest::Method,
    headers: &HeaderMap,
    body: Option<Body>,
) -> Result<reqwest::Response, reqwest::Error> {
    let url = format!("http://{}:{}{}", host, S3_PORT, raw_path_and_query);
    let mut request = client().request(method.clone(), &url);
    if let Some(body) = body {
        request = request.body(reqwest::Body::wrap_stream(body.into_data_stream()));
    }
    for (key, value) in headers.iter() {
        if let Ok(value_str) = value.to_str() {
            request = request.header(key.as_str(), value_str);
        }
    }
    request.send().await
}

async fn send_with_failover(
    hosts: &[String],
    raw_path_and_query: &str,
    method: Method,
    headers: &HeaderMap,
    body: Body,
) -> Result<reqwest::Response, ProxyError> {
    let reqwest_method =
        reqwest::Method::from_bytes(method.as_str().as_bytes()).unwrap_or(reqwest::Method::GET);
    let idempotent = matches!(method, Method::GET | Method::HEAD);
    let attempts = if idempotent { hosts.len().min(2) } else { 1 };
    let start = NEXT_NODE.fetch_add(1, Ordering::Relaxed);
    let mut body = (!idempotent).then_some(body);
    let mut last_error = None;
    for index in rotation(hosts.len(), start).take(attempts) {
        let host = &hosts[index];
        let result = send_to_host(
            host,
            raw_path_and_query,
            &reqwest_method,
            headers,
            body.take(),
        )
        .await;
        match result {
            Ok(response) => return Ok(response),
            Err(e) if e.is_connect() => {
                tracing::warn!(host = %host, error = %e, "garage node unreachable");
                last_error = Some(e);
            }
            Err(e) => return Err(bad_gateway(&e)),
        }
    }
    Err(last_error.map_or_else(
        || error(StatusCode::SERVICE_UNAVAILABLE, "no garage node available"),
        |e| bad_gateway(&e),
    ))
}

fn as_attachment(disposition: Option<&HeaderValue>) -> HeaderValue {
    let parameters = disposition
        .map(HeaderValue::as_bytes)
        .and_then(|value| {
            value
                .iter()
                .position(|byte| *byte == b';')
                .map(|at| &value[at..])
        })
        .unwrap_or_default();
    HeaderValue::from_bytes(&[b"attachment", parameters].concat())
        .unwrap_or(HeaderValue::from_static("attachment"))
}

async fn proxy(
    state: &AppState,
    bucket: &str,
    raw_path_and_query: &str,
    accept_console_presigned: bool,
    method: Method,
    mut headers: HeaderMap,
    body: Body,
) -> Result<impl IntoResponse, ProxyError> {
    reject_traversal(raw_path_and_query)
        .map_err(|_| error(StatusCode::BAD_REQUEST, "invalid object path"))?;
    let access = bucket_access(state, bucket).await?;
    let presigned = accept_console_presigned
        && is_console_presigned(
            &method,
            &headers,
            raw_path_and_query,
            access.master_key_id.as_deref(),
        );
    if access.exposure != "external" && !presigned {
        return Err(error(StatusCode::NOT_FOUND, "bucket not found"));
    }
    headers.remove(COOKIE);
    let hosts = healthy_hosts(state).await?;
    let response = send_with_failover(&hosts, raw_path_and_query, method, &headers, body).await?;

    let status =
        StatusCode::from_u16(response.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let mut response_headers = HeaderMap::new();
    for (key, value) in response.headers().iter() {
        response_headers.insert(key.clone(), value.clone());
    }
    if status.is_success() {
        let disposition = as_attachment(response_headers.get(CONTENT_DISPOSITION));
        response_headers.insert(CONTENT_DISPOSITION, disposition);
    }

    Ok((
        status,
        response_headers,
        Body::from_stream(response.bytes_stream()),
    ))
}

pub async fn proxy_s3_request(
    State(state): State<AppState>,
    Path((bucket, _path)): Path<(String, String)>,
    OriginalUri(uri): OriginalUri,
    method: Method,
    headers: HeaderMap,
    body: Body,
) -> Result<impl IntoResponse, ProxyError> {
    let raw = uri
        .path()
        .strip_prefix("/api/s3")
        .unwrap_or_else(|| uri.path());
    let raw_path_and_query = match uri.query() {
        Some(query) => format!("{}?{}", raw, query),
        None => raw.to_string(),
    };

    proxy(
        &state,
        &bucket,
        &raw_path_and_query,
        false,
        method,
        headers,
        body,
    )
    .await
}

pub async fn proxy_object_data(
    State(state): State<AppState>,
    Path((bucket, _key)): Path<(String, String)>,
    OriginalUri(uri): OriginalUri,
    method: Method,
    headers: HeaderMap,
    body: Body,
) -> Result<impl IntoResponse, ProxyError> {
    let raw = uri
        .path()
        .strip_prefix("/s3data")
        .unwrap_or_else(|| uri.path());
    let raw_path_and_query = match uri.query() {
        Some(query) => format!("{}?{}", raw, query),
        None => raw.to_string(),
    };

    proxy(
        &state,
        &bucket,
        &raw_path_and_query,
        true,
        method,
        headers,
        body,
    )
    .await
}

async fn proxy_storage_host(
    State(state): State<AppState>,
    OriginalUri(uri): OriginalUri,
    method: Method,
    headers: HeaderMap,
    body: Body,
) -> Result<impl IntoResponse, ProxyError> {
    let target = uri.path_and_query().map_or("/", |target| target.as_str());
    let (target, accept_console_presigned) = match target.strip_prefix("/s3data/") {
        Some(_) => (&target["/s3data".len()..], true),
        None => (target, false),
    };
    let bucket = target[1..].split(['/', '?']).next().unwrap_or_default();
    proxy(
        &state,
        bucket,
        target,
        accept_console_presigned,
        method,
        headers,
        body,
    )
    .await
}

fn is_storage_host(headers: &HeaderMap, zone: &str) -> bool {
    headers
        .get(HOST)
        .and_then(|value| value.to_str().ok())
        .and_then(|host| host.split(':').next())
        .is_some_and(|host| host.eq_ignore_ascii_case(&dns_sync::storage_hostname(zone)))
}

pub async fn serve_storage_host(
    State(storage): State<Router>,
    request: Request,
    next: Next,
) -> Response {
    if !is_storage_host(request.headers(), &dns_sync::zone_from_env()) {
        return next.run(request).await;
    }
    storage.oneshot(request).await.into_response()
}

pub fn storage_host_router() -> Router<AppState> {
    Router::new()
        .fallback(proxy_storage_host)
        .layer(map_response(mark_untrusted))
}

pub fn s3_proxy_routes() -> Router<AppState> {
    Router::new()
        .route("/s3/{bucket}/{*path}", any(proxy_s3_request))
        .layer(map_response(mark_untrusted))
}

pub fn object_data_router() -> Router<AppState> {
    Router::new()
        .route("/s3data/{bucket}/{*key}", any(proxy_object_data))
        .layer(map_response(mark_untrusted))
}

#[cfg(test)]
mod tests {
    use super::{as_attachment, is_console_presigned, rotation};
    use axum::http::{header::AUTHORIZATION, HeaderMap, HeaderValue, Method};

    #[test]
    fn only_urls_signed_with_the_master_key_count_as_console_presigned() {
        let accepted = |method: Method, query: &str, master: Option<&str>| {
            let target = format!("/bucket/key{query}");
            is_console_presigned(&method, &HeaderMap::new(), &target, master)
        };
        let signed = "?x=1&X-Amz-Credential=GKmaster%2F20270102%2Fgarage%2Fs3%2Faws4_request";
        let master = Some("GKmaster");
        assert!(accepted(Method::GET, signed, master));
        assert!(accepted(Method::PUT, signed, master));
        assert!(!accepted(Method::DELETE, signed, master));
        assert!(!accepted(Method::GET, signed, Some("GKother")));
        assert!(!accepted(Method::GET, signed, None));
        assert!(!accepted(Method::GET, "", master));
        assert!(!accepted(Method::GET, "?X-Amz-Credential=", Some("")));
        for name in ["x-amz-credential", "X-Amz%2DCredential"] {
            let doubled = format!("{signed}&{name}=GKown%2F20270102");
            assert!(!accepted(Method::GET, &doubled, master), "{name}");
        }

        let headers = HeaderMap::from_iter([(AUTHORIZATION, HeaderValue::from_static("AWS4"))]);
        let target = format!("/bucket/key{signed}");
        assert!(!is_console_presigned(
            &Method::GET,
            &headers,
            &target,
            master
        ));
    }

    #[test]
    fn objects_are_always_attachments_and_keep_their_filename() {
        let forced = |value: &'static str| as_attachment(Some(&HeaderValue::from_static(value)));
        assert_eq!(as_attachment(None), "attachment");
        assert_eq!(forced("inline"), "attachment");
        assert_eq!(
            forced("inline; filename=\"a.html\""),
            "attachment; filename=\"a.html\""
        );
        assert_eq!(
            forced("attachment; filename=\"b.pdf\""),
            "attachment; filename=\"b.pdf\""
        );
    }

    #[test]
    fn rotation_starts_at_offset_and_wraps() {
        assert_eq!(rotation(3, 0).collect::<Vec<_>>(), vec![0, 1, 2]);
        assert_eq!(rotation(3, 4).collect::<Vec<_>>(), vec![1, 2, 0]);
    }

    #[test]
    fn rotation_survives_counter_overflow() {
        assert_eq!(rotation(3, usize::MAX).count(), 3);
    }

    #[test]
    fn successive_starts_cover_every_node() {
        let firsts: Vec<_> = (0..6).map(|n| rotation(3, n).next().unwrap()).collect();
        assert_eq!(firsts, vec![0, 1, 2, 0, 1, 2]);
    }
}
