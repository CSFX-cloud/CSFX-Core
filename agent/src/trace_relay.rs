use axum::{
    body::Bytes,
    extract::{ConnectInfo, Path, State},
    http::{
        header::{CONTENT_ENCODING, CONTENT_TYPE},
        HeaderMap, StatusCode,
    },
};
use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::{LazyLock, Mutex, PoisonError},
    time::Instant,
};
use tokio::sync::Semaphore;
use tracing::{debug, warn};

use crate::client::AssignedWorkload;
use crate::server::ServerState;

pub const MAX_EXPORT_BYTES: usize = 4 * 1024 * 1024;
pub const PROTOBUF: &str = "application/x-protobuf";
const CONCURRENT_EXPORTS: usize = 4;

const VM_RUNTIME: &str = "vm";
const USER_EXPORTER_KEYS: [&str; 2] = [
    "OTEL_EXPORTER_OTLP_ENDPOINT",
    "OTEL_EXPORTER_OTLP_TRACES_ENDPOINT",
];

// shortcut: one fixed budget per resource group and agent, make it per plan once tenants have quotas
const BUDGET_BYTES_PER_SECOND: f64 = 1024.0 * 1024.0;
const BUDGET_BURST_BYTES: f64 = 8.0 * 1024.0 * 1024.0;

static EXPORTS: LazyLock<Semaphore> = LazyLock::new(|| Semaphore::new(CONCURRENT_EXPORTS));
static BUDGETS: LazyLock<Mutex<HashMap<String, Budget>>> = LazyLock::new(Mutex::default);

struct Budget {
    bytes: f64,
    refilled: Instant,
}

fn admit(budgets: &mut HashMap<String, Budget>, group: &str, size: usize, now: Instant) -> bool {
    let budget = budgets.entry(group.to_string()).or_insert(Budget {
        bytes: BUDGET_BURST_BYTES,
        refilled: now,
    });
    let earned = now.duration_since(budget.refilled).as_secs_f64() * BUDGET_BYTES_PER_SECOND;
    budget.bytes = (budget.bytes + earned).min(BUDGET_BURST_BYTES);
    budget.refilled = now;
    if budget.bytes < size as f64 {
        return false;
    }
    budget.bytes -= size as f64;
    true
}

fn within_budget(group: &str, size: usize) -> bool {
    let mut budgets = BUDGETS.lock().unwrap_or_else(PoisonError::into_inner);
    admit(&mut budgets, group, size, Instant::now())
}

fn is_uncompressed(headers: &HeaderMap) -> bool {
    headers
        .get(CONTENT_ENCODING)
        .and_then(|value| value.to_str().ok())
        .is_none_or(|encoding| encoding.trim().eq_ignore_ascii_case("identity"))
}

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
    if !is_protobuf(&headers) || !is_uncompressed(&headers) {
        return Err(StatusCode::UNSUPPORTED_MEDIA_TYPE);
    }
    let group_id = group_id.to_string();
    let Some(workload_id) = crate::rg_ipam::claimed_by(&group_id, &addr.ip().to_string()).await
    else {
        debug!(source = %addr, resource_group_id = %group_id, "rejected trace export from unknown guest");
        return Err(StatusCode::FORBIDDEN);
    };
    if !within_budget(&group_id, body.len()) {
        return Err(StatusCode::TOO_MANY_REQUESTS);
    }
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
            debug!(workload_id = %workload_id, status = %status, "gateway refused trace export");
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

pub fn with_exporter(
    workload: &AssignedWorkload,
    port: Option<u16>,
) -> Option<HashMap<String, String>> {
    let (Some(group), Some(port)) = (workload.resource_group_id.as_deref(), port) else {
        return workload.env_vars.clone();
    };
    if workload.runtime_class == VM_RUNTIME {
        return workload.env_vars.clone();
    }
    let mut env = workload.env_vars.clone().unwrap_or_default();
    if !USER_EXPORTER_KEYS.iter().any(|key| env.contains_key(*key)) {
        env.insert(
            "OTEL_EXPORTER_OTLP_TRACES_ENDPOINT".to_string(),
            csfx_agent_api::trace_export_url(group, port),
        );
        env.insert(
            "OTEL_EXPORTER_OTLP_TRACES_PROTOCOL".to_string(),
            "http/protobuf".to_string(),
        );
        env.insert(
            "OTEL_EXPORTER_OTLP_TRACES_COMPRESSION".to_string(),
            "none".to_string(),
        );
    }
    let service = workload
        .service_name
        .clone()
        .unwrap_or_else(|| workload.id.clone());
    env.entry("OTEL_SERVICE_NAME".to_string())
        .or_insert(service);
    env.entry("OTEL_RESOURCE_ATTRIBUTES".to_string())
        .or_insert_with(|| {
            format!(
                "csfx.workload.id={},csfx.resource_group.id={group}",
                workload.id
            )
        });
    Some(env)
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

    fn workload(env: Option<HashMap<String, String>>, runtime_class: &str) -> AssignedWorkload {
        serde_json::from_value(serde_json::json!({
            "id": "w1", "image": "app", "cpu_millicores": 100, "memory_bytes": 1, "env_vars": env,
            "volume_mounts": null, "service_name": "orders", "restart_policy": "always", "max_restarts": null,
            "resource_group_id": "g1", "resource_group_cidr": "10.0.0.0/24", "runtime_class": runtime_class, "disk_bytes": 1
        }))
        .unwrap()
    }

    #[test]
    fn containers_get_the_relay_as_trace_exporter() {
        let env = with_exporter(&workload(None, "container"), Some(7443)).unwrap();
        assert_eq!(
            env["OTEL_EXPORTER_OTLP_TRACES_ENDPOINT"],
            "http://csfx.svc.g1.internal:7443/otlp/g1/v1/traces"
        );
        assert_eq!(env["OTEL_EXPORTER_OTLP_TRACES_PROTOCOL"], "http/protobuf");
        assert_eq!(env["OTEL_EXPORTER_OTLP_TRACES_COMPRESSION"], "none");
        assert_eq!(env["OTEL_SERVICE_NAME"], "orders");
        assert_eq!(
            env["OTEL_RESOURCE_ATTRIBUTES"],
            "csfx.workload.id=w1,csfx.resource_group.id=g1"
        );
    }

    #[test]
    fn user_exporter_settings_win() {
        let own = HashMap::from([
            (
                "OTEL_EXPORTER_OTLP_ENDPOINT".to_string(),
                "https://collector.example".to_string(),
            ),
            ("OTEL_SERVICE_NAME".to_string(), "mine".to_string()),
        ]);
        let env = with_exporter(&workload(Some(own), "container"), Some(7443)).unwrap();
        assert!(!env.contains_key("OTEL_EXPORTER_OTLP_TRACES_ENDPOINT"));
        assert_eq!(env["OTEL_SERVICE_NAME"], "mine");
    }

    #[test]
    fn vms_and_agents_without_a_port_are_left_alone() {
        assert_eq!(with_exporter(&workload(None, "vm"), Some(7443)), None);
        assert_eq!(with_exporter(&workload(None, "container"), None), None);
    }

    #[test]
    fn group_budgets_refill_over_time_and_stay_separate() {
        let mut budgets = HashMap::new();
        let start = Instant::now();
        let burst = BUDGET_BURST_BYTES as usize;
        assert!(admit(&mut budgets, "a", burst, start));
        assert!(!admit(&mut budgets, "a", 1, start));
        assert!(admit(&mut budgets, "b", burst, start));
        let later = start + std::time::Duration::from_secs(1);
        assert!(admit(
            &mut budgets,
            "a",
            BUDGET_BYTES_PER_SECOND as usize,
            later
        ));
        assert!(!admit(&mut budgets, "a", 1024, later));
    }

    #[test]
    fn only_identity_encoding_is_accepted() {
        let mut headers = HeaderMap::new();
        assert!(is_uncompressed(&headers));
        headers.insert(CONTENT_ENCODING, "identity".parse().unwrap());
        assert!(is_uncompressed(&headers));
        headers.insert(CONTENT_ENCODING, "gzip".parse().unwrap());
        assert!(!is_uncompressed(&headers));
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
