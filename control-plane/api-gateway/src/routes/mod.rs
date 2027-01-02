use super::AppState;
use crate::auth::rate_limit::{ClientIpKeyExtractor, JwtOrIpKeyExtractor};
use crate::utils::router_ext::RouterExt;
use axum::body::Body;
use axum::http::header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE};
use axum::http::{HeaderName, Method};
use axum::http::{HeaderValue, Request, Response};
use axum::Router;
use shared::internal_auth::{restrict, RouteCallers, SCHEDULER};
use std::sync::Arc;
use std::time::Duration;
use tower_governor::{governor::GovernorConfigBuilder, GovernorLayer};
use tower_http::cors::CorsLayer;
use tower_http::services::{ServeDir, ServeFile};
use tower_http::trace::TraceLayer;
use tracing::{info_span, Span};

pub mod agent_logs;
pub mod agent_proxy;
pub mod agent_stream;
pub mod agents;
pub mod app_proxy;
pub mod buckets;
pub mod ceph_storage;
pub mod cluster;
pub mod cluster_vip;
pub mod database_operations;
pub mod databases;
pub mod dns_records;
pub mod events;
pub mod exports;
mod function_invocations;
mod function_jobs;
mod function_quota;
mod function_schedules;
pub mod function_versions;
pub mod functions;
pub mod identity_providers;
pub mod image_resolution;
pub mod ingress;
pub mod ingress_auth;
pub mod ingress_gateways;
pub mod kubernetes;
pub mod kubernetes_nodes;
pub mod logs;
pub mod managed_services;
pub mod master_scheduling;
pub mod masters;
pub mod networks;
pub mod organizations;
pub mod proxy;
pub mod registries;
pub mod registry;
pub mod releases;
pub mod resource_counts;
pub mod resource_group_agent;
pub mod resource_group_network;
pub mod resource_group_site_links;
pub mod resource_groups;
pub mod roles;
pub mod s3_proxy;
pub mod services;
pub mod settings;
pub mod setup;
pub mod site_registry;
pub mod site_usage;
pub mod sites;
pub mod ssh_access;
pub mod ssh_certificates;
pub mod sso;
pub mod system;
pub mod topology;
pub mod traces;
pub mod update;
pub mod update_rollout;
pub mod users;
pub mod vault_settings;
pub mod vaults;
pub mod volumes;
pub mod workloads;

fn replenish_period(requests_per_second: u64) -> Duration {
    Duration::from_secs_f64(1.0 / requests_per_second.max(1) as f64)
}

fn static_service() -> ServeDir<tower_http::set_status::SetStatus<ServeFile>> {
    let static_dir = std::env::var("STATIC_DIR").unwrap_or_else(|_| "app/build".to_string());
    let index_path = format!("{}/index.html", static_dir);
    ServeDir::new(&static_dir).not_found_service(ServeFile::new(&index_path))
}

fn cors_origins() -> Vec<HeaderValue> {
    ["FRONTEND_URL", "CORS_ALLOWED_ORIGINS"]
        .iter()
        .filter_map(|name| std::env::var(name).ok())
        .flat_map(|value| {
            value
                .split(',')
                .map(str::trim)
                .map(String::from)
                .collect::<Vec<_>>()
        })
        .filter(|origin| !origin.is_empty())
        .filter_map(|origin| origin.parse::<HeaderValue>().ok())
        .collect()
}

const INTERNAL_CALLERS: &[RouteCallers] = &[
    (
        Method::POST,
        "/internal/agents/{agent_id}/notify-assignment",
        &[SCHEDULER],
    ),
    (
        Method::POST,
        "/internal/resource-groups/{group_id}/resolve-image",
        &[SCHEDULER],
    ),
];

pub fn create_internal_router() -> Router<AppState> {
    let router = Router::new()
        .merge(agent_stream::agent_stream_internal_routes())
        .merge(image_resolution::image_resolution_internal_routes());
    restrict(router, INTERNAL_CALLERS)
}

/// Creates the main application router and logs all registered routes.
pub fn create_router(state: AppState) -> Router<AppState> {
    let rate_limit_per_second: u64 = std::env::var("RATE_LIMIT_PER_SECOND")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(500);

    let burst_size: u32 = std::env::var("RATE_LIMIT_BURST")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1000);

    let governor_config = Arc::new(
        GovernorConfigBuilder::default()
            .key_extractor(JwtOrIpKeyExtractor::new())
            .period(replenish_period(rate_limit_per_second))
            .burst_size(burst_size)
            .finish()
            .expect("invalid rate limit configuration"),
    );

    let object_rate_limit_per_second: u64 = std::env::var("S3_RATE_LIMIT_PER_SECOND")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(2000);

    let object_burst_size: u32 = std::env::var("S3_RATE_LIMIT_BURST")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(4000);

    let object_governor_config = Arc::new(
        GovernorConfigBuilder::default()
            .key_extractor(ClientIpKeyExtractor)
            .period(replenish_period(object_rate_limit_per_second))
            .burst_size(object_burst_size)
            .finish()
            .expect("invalid object rate limit configuration"),
    );

    let login_rate_limit_per_second: u64 = std::env::var("LOGIN_RATE_LIMIT_PER_SECOND")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1);

    let login_burst_size: u32 = std::env::var("LOGIN_RATE_LIMIT_BURST")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(10);

    let login_governor_config = Arc::new(
        GovernorConfigBuilder::default()
            .key_extractor(ClientIpKeyExtractor)
            .period(replenish_period(login_rate_limit_per_second))
            .burst_size(login_burst_size)
            .finish()
            .expect("invalid login rate limit configuration"),
    );

    let allowed_origins = cors_origins();
    tracing::info!(origins = ?allowed_origins, "cors configured");

    let cors = CorsLayer::new()
        .allow_origin(allowed_origins)
        .allow_methods(vec![
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers(vec![
            AUTHORIZATION,
            ACCEPT,
            CONTENT_TYPE,
            HeaderName::from_static("x-csfx-csrf"),
        ])
        .expose_headers([HeaderName::from_static(
            shared::pagination::NEXT_CURSOR_HEADER,
        )])
        .allow_credentials(true);

    let internal_api_router = Router::new().merge(registry::registry_routes());

    let agent_unmetered_router = Router::new()
        .merge(agents::agents_unmetered_routes())
        .merge(site_registry::site_registry_routes())
        .merge(ceph_storage::ceph_agent_routes())
        .merge(agent_logs::agent_logs_routes())
        .merge(resource_group_agent::resource_groups_agent_routes())
        .merge(services::service_agent_routes())
        .merge(agent_stream::agent_stream_routes())
        .merge(traces::traces_agent_routes());

    let rate_limited_router = Router::new()
        .merge(agent_proxy::agent_proxy_routes())
        .merge(agents::agents_routes())
        .merge(buckets::buckets_routes())
        .merge(vaults::vaults_routes())
        .merge(vault_settings::vault_settings_routes())
        .merge(sites::sites_routes())
        .merge(registries::registries_routes())
        .merge(site_usage::usage_routes())
        .merge(cluster::cluster_routes())
        .merge(masters::masters_routes())
        .merge(cluster_vip::cluster_vip_routes())
        .merge(identity_providers::identity_provider_routes())
        .merge(roles::roles_routes())
        .merge(networks::networks_routes())
        .merge(organizations::routes())
        .merge(ssh_access::routes())
        .merge(ssh_certificates::routes())
        .merge(system::routes())
        .merge(resource_counts::routes())
        .merge(users::users_routes())
        .merge(volumes::volumes_routes())
        .merge(workloads::workloads_routes())
        .merge(events::events_routes())
        .merge(resource_groups::resource_groups_routes())
        .merge(resource_group_site_links::resource_group_site_link_routes())
        .merge(functions::functions_routes())
        .merge(services::service_routes())
        .merge(kubernetes::kubernetes_routes())
        .merge(kubernetes_nodes::kubernetes_node_routes())
        .merge(databases::database_routes())
        .merge(database_operations::database_operation_routes())
        .merge(ingress::ingress_routes_router())
        .merge(ingress_gateways::ingress_gateways_router())
        .merge(dns_records::dns_records_router())
        .merge(logs::logs_routes())
        .merge(topology::topology_routes())
        .merge(traces::traces_routes())
        .merge(settings::settings_routes())
        .merge(master_scheduling::master_scheduling_routes())
        .merge(ceph_storage::ceph_storage_routes())
        .merge(exports::exports_routes())
        .merge(s3_proxy::s3_proxy_routes())
        .layer(axum::middleware::from_fn(crate::audit::audit_user_actions))
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            crate::idempotency::guard,
        ))
        .layer(GovernorLayer::new(governor_config));

    let login_rate_limited_router = Router::new()
        .merge(users::public_users_routes())
        .merge(setup::routes())
        .merge(sso::sso_routes())
        .merge(sites::sites_hook_routes())
        .layer(GovernorLayer::new(login_governor_config));

    let api_router = Router::new()
        .merge(agent_unmetered_router)
        .merge(system::readiness_routes())
        .merge(rate_limited_router)
        .merge(login_rate_limited_router)
        .merge(update::routes())
        .merge(ingress_auth::ingress_auth_routes())
        .merge(releases::routes());

    let router = Router::new()
        .merge(
            s3_proxy::object_data_router()
                .layer(GovernorLayer::new(object_governor_config.clone())),
        )
        .logged_nest("/api", api_router)
        .logged_nest("/api", internal_api_router);
    let storage_router = s3_proxy::storage_host_router()
        .layer(GovernorLayer::new(object_governor_config))
        .with_state(state.clone());
    let router = match std::env::var("APP_URL") {
        Ok(app_url) => {
            router.fallback(move |request| app_proxy::forward_dashboard(app_url.clone(), request))
        }
        Err(_) => router.fallback_service(static_service()),
    };
    let router = router
        .layer(axum::middleware::from_fn_with_state(
            storage_router,
            s3_proxy::serve_storage_host,
        ))
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(|request: &Request<Body>| {
                    info_span!(
                        "http_request",
                        method = %request.method(),
                        path = %request.uri().path(),
                        version = ?request.version(),
                    )
                })
                .on_request(|_request: &Request<Body>, _span: &Span| {
                    tracing::info!(target: "csfx::http_access", "started processing request")
                })
                .on_response(
                    |response: &Response<Body>, latency: std::time::Duration, _span: &Span| {
                        let status = response.status();
                        if status.is_server_error() {
                            tracing::error!(
                                target: "csfx::http_access",
                                status = status.as_u16(),
                                latency_ms = latency.as_millis(),
                                "request failed"
                            );
                        } else if status.is_client_error() {
                            tracing::warn!(
                                target: "csfx::http_access",
                                status = status.as_u16(),
                                latency_ms = latency.as_millis(),
                                "request rejected"
                            );
                        } else {
                            tracing::info!(
                                target: "csfx::http_access",
                                status = status.as_u16(),
                                latency_ms = latency.as_millis(),
                                "finished processing request"
                            );
                        }
                    },
                ),
        )
        .layer(cors)
        .layer(axum::middleware::from_fn(
            crate::security_headers::apply,
        ));
    shared::observability::instrument(router)
}
