use axum::{
    body::Bytes,
    extract::{ConnectInfo, Path, State},
    http::{header::CONTENT_TYPE, HeaderMap, StatusCode},
};
use std::{net::SocketAddr, sync::LazyLock};
use tokio::sync::Semaphore;
use tracing::warn;

use crate::server::ServerState;

pub const MAX_EXPORT_BYTES: usize = 4 * 1024 * 1024;
pub const PROTOBUF: &str = "application/x-protobuf";
const CONCURRENT_EXPORTS: usize = 4;

static EXPORTS: LazyLock<Semaphore> = LazyLock::new(|| Semaphore::new(CONCURRENT_EXPORTS));

fn is_protobuf(headers: &HeaderMap) -> bool {
    headers
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .is_some_and(|media| media.trim().eq_ignore_ascii_case(PROTOBUF))
}

pub async fn relay(
    State(state): State<ServerState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Path(group_id): Path<uuid::Uuid>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<([(axum::http::HeaderName, &'static str); 1], Bytes), StatusCode> {
    if !is_protobuf(&headers) {
        return Err(StatusCode::UNSUPPORTED_MEDIA_TYPE);
    }
    let group_id = group_id.to_string();
    let Some(workload_id) = crate::rg_ipam::claimed_by(&group_id, &addr.ip().to_string()).await
    else {
        warn!(source = %addr, resource_group_id = %group_id, "rejected trace export from unknown guest");
        return Err(StatusCode::FORBIDDEN);
    };
    let Ok(_permit) = EXPORTS.try_acquire() else {
        return Err(StatusCode::TOO_MANY_REQUESTS);
    };
    match state
        .api_client
        .forward_traces(&group_id, &workload_id, body)
        .await
    {
        Ok(status) if status.is_success() => Ok(([(CONTENT_TYPE, PROTOBUF)], Bytes::new())),
        Ok(status) if status.is_client_error() => {
            warn!(workload_id = %workload_id, status = %status, "gateway refused trace export");
            Err(StatusCode::BAD_REQUEST)
        }
        Ok(status) => {
            warn!(workload_id = %workload_id, status = %status, "gateway failed to store trace export");
            Err(StatusCode::SERVICE_UNAVAILABLE)
        }
        Err(e) => {
            warn!(workload_id = %workload_id, error = %e, "failed to forward trace export");
            Err(StatusCode::SERVICE_UNAVAILABLE)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn guest_server() -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = listener.local_addr().unwrap().to_string();
        let router = crate::server::guest_router(crate::server::tests::state());
        tokio::spawn(crate::server::serve(listener, router));
        base
    }

    fn export_url(base: &str) -> String {
        format!("http://{base}/otlp/{}/v1/traces", uuid::Uuid::new_v4())
    }

    #[tokio::test]
    async fn exports_from_unknown_guests_are_refused() {
        let base = guest_server().await;
        let response = reqwest::Client::new()
            .post(export_url(&base))
            .header(CONTENT_TYPE.as_str(), PROTOBUF)
            .body(vec![1, 2, 3])
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 403);
    }

    #[tokio::test]
    async fn json_exports_are_not_supported() {
        let base = guest_server().await;
        let response = reqwest::Client::new()
            .post(export_url(&base))
            .header(CONTENT_TYPE.as_str(), "application/json")
            .body("{}")
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 415);
    }

    #[test]
    fn protobuf_media_type_ignores_parameters_and_case() {
        let mut headers = HeaderMap::new();
        headers.insert(
            CONTENT_TYPE,
            "Application/X-Protobuf; charset=binary".parse().unwrap(),
        );
        assert!(is_protobuf(&headers));
        headers.insert(CONTENT_TYPE, "application/json".parse().unwrap());
        assert!(!is_protobuf(&headers));
    }
}
