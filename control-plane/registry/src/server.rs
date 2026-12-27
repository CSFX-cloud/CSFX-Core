use axum::{
    http::StatusCode,
    response::IntoResponse,
    routing::{delete, get, post},
    Router,
};
use reqwest::Client;
use sea_orm::DatabaseConnection;
use std::sync::Arc;

use crate::{
    handlers::{admin, agent, master_join, pki, ssh_certificates, vault_principals},
    services::{
        api_keys::ApiKeyManager, bootstrap_tokens::BootstrapTokenManager,
        mgmt_ipam::MgmtIpamService, pki::PkiService, registry::AgentRegistry, tokens::TokenManager,
    },
};
use axum::http::Method;
use shared::internal_auth::{restrict, RouteCallers, API_GATEWAY};

pub const CALLERS: &[RouteCallers] = &[
    (Method::POST, "/admin/agents/pre-register", &[API_GATEWAY]),
    (Method::GET, "/admin/agents/pending", &[API_GATEWAY]),
    (
        Method::DELETE,
        "/admin/agents/pending/{agent_id}",
        &[API_GATEWAY],
    ),
    (Method::GET, "/admin/tokens", &[API_GATEWAY]),
    (Method::POST, "/admin/bootstrap-tokens", &[API_GATEWAY]),
    (Method::GET, "/admin/bootstrap-tokens", &[API_GATEWAY]),
    (
        Method::POST,
        "/admin/bootstrap-tokens/{id}/revoke",
        &[API_GATEWAY],
    ),
    (Method::GET, "/admin/agents", &[API_GATEWAY]),
    (Method::GET, "/admin/agents/{agent_id}", &[API_GATEWAY]),
    (Method::DELETE, "/admin/agents/{agent_id}", &[API_GATEWAY]),
    (Method::GET, "/admin/statistics", &[API_GATEWAY]),
    (
        Method::POST,
        "/admin/agents/{agent_id}/revoke",
        &[API_GATEWAY],
    ),
    (
        Method::GET,
        "/admin/agents/{agent_id}/endpoint",
        &[API_GATEWAY],
    ),
    (Method::GET, "/pki/crl", &[API_GATEWAY]),
    (Method::POST, "/internal/agent-proxy-ticket", &[API_GATEWAY]),
    (Method::POST, "/internal/master-join-secret", &[API_GATEWAY]),
    (Method::POST, "/internal/ssh-certificates", &[API_GATEWAY]),
    (Method::PUT, "/internal/vault-principals", &[API_GATEWAY]),
    (Method::DELETE, "/internal/vault-principals", &[API_GATEWAY]),
    (Method::POST, "/agents/register", &[API_GATEWAY]),
    (Method::POST, "/agents/{agent_id}/heartbeat", &[API_GATEWAY]),
    (
        Method::POST,
        "/agents/{agent_id}/certificate",
        &[API_GATEWAY],
    ),
    (
        Method::POST,
        "/agents/{agent_id}/rotate-certificate",
        &[API_GATEWAY],
    ),
];

#[derive(Clone)]
pub struct AppState {
    pub token_manager: Arc<TokenManager>,
    pub bootstrap_token_manager: Arc<BootstrapTokenManager>,
    pub api_key_manager: Arc<ApiKeyManager>,
    pub agent_registry: Arc<AgentRegistry>,
    pub pki_service: Arc<PkiService>,
    pub openbao: shared::openbao::OpenBao,
    pub mgmt_ipam: Arc<MgmtIpamService>,
    pub db: DatabaseConnection,
    pub scheduler_url: String,
    pub gateway_url: String,
    pub http_client: Client,
    pub etcd_endpoints: Vec<String>,
    pub etcd: Arc<tokio::sync::OnceCell<etcd_client::Client>>,
}

impl AppState {
    pub async fn etcd_client(&self) -> Result<etcd_client::Client, etcd_client::Error> {
        self.etcd
            .get_or_try_init(|| shared::etcd::connect(&self.etcd_endpoints))
            .await
            .cloned()
    }
}

pub async fn health_check() -> impl IntoResponse {
    (StatusCode::OK, "Registry Service OK")
}

pub fn create_router(state: AppState) -> Router {
    let router = Router::new()
        .route("/health", get(health_check))
        .route(
            "/admin/agents/pre-register",
            post(admin::pre_register_agent),
        )
        .route("/admin/agents/pending", get(admin::list_pending_agents))
        .route(
            "/admin/agents/pending/{agent_id}",
            delete(admin::delete_pending_agent),
        )
        .route("/admin/tokens", get(admin::list_tokens))
        .route(
            "/admin/bootstrap-tokens",
            post(admin::create_bootstrap_token),
        )
        .route("/admin/bootstrap-tokens", get(admin::list_bootstrap_tokens))
        .route(
            "/admin/bootstrap-tokens/{id}/revoke",
            post(admin::revoke_bootstrap_token),
        )
        .route("/admin/agents", get(admin::list_agents))
        .route("/admin/agents/{agent_id}", get(admin::get_agent))
        .route("/admin/agents/{agent_id}", delete(admin::deregister_agent))
        .route("/admin/statistics", get(admin::get_statistics))
        .route(
            "/admin/agents/{agent_id}/revoke",
            post(pki::revoke_certificate),
        )
        .route(
            "/admin/agents/{agent_id}/endpoint",
            get(pki::get_agent_endpoint),
        )
        .route("/pki/crl", get(pki::get_crl))
        .route(
            "/internal/agent-proxy-ticket",
            post(pki::issue_proxy_ticket),
        )
        .route(
            "/internal/master-join-secret",
            post(master_join::issue_secret),
        )
        .route("/internal/ssh-certificates", post(ssh_certificates::issue))
        .route(
            "/internal/vault-principals",
            axum::routing::put(vault_principals::apply_principal)
                .delete(vault_principals::remove_principal),
        )
        .route("/agents/register", post(agent::register_agent))
        .route("/agents/{agent_id}/heartbeat", post(agent::heartbeat))
        .route(
            "/agents/{agent_id}/certificate",
            post(pki::issue_certificate),
        )
        .route(
            "/agents/{agent_id}/rotate-certificate",
            post(pki::rotate_certificate),
        )
        .with_state(state);
    restrict(shared::observability::instrument(router), CALLERS)
}
