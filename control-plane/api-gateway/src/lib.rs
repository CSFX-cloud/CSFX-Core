use sea_orm::DbConn;
use utoipa::OpenApi;

pub mod admins;
pub mod audit;
pub mod audit_forward;
pub mod auth;
pub mod auth_service;
pub mod cache_sync;
pub mod cef;
pub mod console_pin;
pub mod databases;
pub mod db;
pub mod dns_sync;
pub mod etcd_member_helper;
pub mod etcd_members;
pub mod export;
pub mod functions;
pub mod gateway_reconciler;
pub mod hostname_policy;
pub mod https_redirect;
pub mod idempotency;
pub mod ingress_backends;
pub mod ingress_sync;
pub mod init;
pub mod kubernetes;
pub mod managed_services;
pub mod oidc;
pub use shared::openbao;
pub mod client_certificate;
pub mod prune;
pub mod rbac_service;
pub mod recovery;
pub mod role_grants;
pub mod routes;
pub mod secret_rotation;
pub mod security_headers;
pub mod service_client;
pub mod settings_store;
pub mod setup;
pub mod site_client;
pub mod site_service;
pub mod ssh_certificate_store;
pub mod system_collector;
pub mod telemetry;
pub mod tls;
pub mod traces;
pub use shared::ttl_cache;
pub mod resource_group_teardown;
pub mod utils;
pub mod vault_rules;
pub mod vault_service;
pub mod vault_store;
pub mod vip;
pub mod workload_images;
pub mod workload_secrets;
pub mod zone_cert;

use routes::users::{AuthResponse, LoginRequest, PublicKeyResponse, UserProfileResponse};

#[derive(OpenApi)]
#[openapi(
    paths(
        routes::users::login_user,
        routes::users::logout_user,
        routes::users::get_public_key,
        routes::users::get_user_profile,
        routes::users::validate_session,
        routes::users::setup_2fa,
        routes::users::enable_2fa,
        routes::users::disable_2fa,
        routes::users::change_password,
        routes::users::change_email,
    ),
    components(
        schemas(
            LoginRequest,
            AuthResponse,
            PublicKeyResponse,
            UserProfileResponse,
        )
    ),
    tags(
        (name = "Authentication", description = "User authentication and session management"),
        (name = "Encryption", description = "RSA public key for password encryption"),
        (name = "Agents", description = "Agent listing and metrics"),
        (name = "Volumes", description = "Volume lifecycle management (proxied to volume-manager)"),
        (name = "Workloads", description = "Workload scheduling (proxied to scheduler)"),
        (name = "Networks", description = "SDN network management (proxied to sdn-controller)"),
        (name = "Events", description = "Failover and system events (proxied to failover-controller)"),
        (name = "System", description = "Control plane system info and metrics"),
    ),
    modifiers(&SecurityAddon),
    info(
        title = "CSFX Control Plane API",
        version = "0.2.0",
        description = "CSFX Control Plane — agent registry, workload scheduling, volume management, SDN, failover, RBAC",
        contact(
            name = "CS-Foundry Team",
            email = "support@cs-foundry.com"
        )
    ),
    servers(
        (url = "http://localhost:8000/api", description = "Local development server")
    )
)]
pub struct ApiDoc;

struct SecurityAddon;

impl utoipa::Modify for SecurityAddon {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        if let Some(components) = openapi.components.as_mut() {
            components.add_security_scheme(
                "bearer_auth",
                utoipa::openapi::security::SecurityScheme::Http(
                    utoipa::openapi::security::Http::new(
                        utoipa::openapi::security::HttpAuthScheme::Bearer,
                    ),
                ),
            );
            components.add_security_scheme(
                "api_key",
                utoipa::openapi::security::SecurityScheme::ApiKey(
                    utoipa::openapi::security::ApiKey::Header(
                        utoipa::openapi::security::ApiKeyValue::new("X-API-Key"),
                    ),
                ),
            );
        }
    }
}

#[derive(Clone)]
pub struct AppState {
    pub function_history: functions::history::History,
    pub db_conn: DbConn,
    pub agent_db: DbConn,
    pub agent_log_db: DbConn,
    pub service_client: service_client::ServiceClient,
    pub default_org_id: uuid::Uuid,
    pub agent_stream_registry: routes::agent_stream::AgentStreamRegistry,
    pub openbao: Option<openbao::OpenBao>,
    pub site_builder: Option<site_client::SiteBuilder>,
}
