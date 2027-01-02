use api_gateway::{
    cache_sync, client_certificate, db, functions, gateway_reconciler, idempotency, ingress_sync,
    init, openbao, prune, recovery, registry_tunnel, routes, service_client, site_client,
    telemetry, tls, vault_service, AppState,
};
use axum_server::tls_rustls::RustlsConfig;
use std::net::SocketAddr;
#[cfg(debug_assertions)]
use utoipa::OpenApi;
#[cfg(debug_assertions)]
use utoipa_swagger_ui::SwaggerUi;

async fn connect_or_exit(name: &str, default_max_connections: u32) -> sea_orm::DbConn {
    match shared::db::establish_pool(name, default_max_connections).await {
        Ok(conn) => conn,
        Err(e) => {
            tracing::error!(error = %e, pool = name, "failed to connect to database");
            std::process::exit(1);
        }
    }
}

fn connect_openbao() -> Option<openbao::OpenBao> {
    match openbao::OpenBao::from_environment() {
        Ok(client) => {
            tracing::info!("openbao client configured");
            Some(client)
        }
        Err(error) => {
            tracing::warn!(error = %error, "openbao client unavailable, vault endpoints disabled");
            None
        }
    }
}

async fn spawn_internal_listener(app: axum::Router) {
    let addr = shared::internal_auth::gateway_internal_addr();
    let listener = match tokio::net::TcpListener::bind(&addr).await {
        Ok(listener) => listener,
        Err(error) => {
            tracing::error!(error = %error, addr = %addr, "failed to bind internal listener");
            std::process::exit(1);
        }
    };
    tracing::info!(addr = %addr, "internal listener started");
    tokio::spawn(async move {
        if let Err(error) = axum::serve(listener, app).await {
            tracing::error!(error = %error, "internal listener stopped");
            std::process::exit(1);
        }
    });
}

async fn spawn_registry_tunnel(listen_addr: &str, config: RustlsConfig) {
    let Some(upstream) = std::env::var(registry_tunnel::UPSTREAM_VARIABLE)
        .ok()
        .filter(|upstream| !upstream.is_empty())
    else {
        return;
    };
    let addr = format!("{listen_addr}:{}", registry_tunnel::PORT);
    match tokio::net::TcpListener::bind(&addr).await {
        Ok(listener) => {
            tracing::info!(addr = %addr, upstream = %upstream, "registry tunnel started");
            tokio::spawn(registry_tunnel::serve(listener, config, upstream));
        }
        Err(error) => {
            tracing::error!(error = %error, addr = %addr, "failed to bind registry tunnel");
            std::process::exit(1);
        }
    }
}

#[tokio::main]
async fn main() {
    dotenvy::dotenv().ok();

    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(exit_code) = recovery::dispatch(&args).await {
        std::process::exit(exit_code);
    }

    rustls::crypto::ring::default_provider()
        .install_default()
        .expect("failed to install rustls crypto provider");
    shared::env_secrets::init().expect("failed to load environment encryption key");

    let log_receiver = telemetry::init_tracing();
    tracing::info!("api-gateway starting");

    if let Err(error) = shared::internal_auth::start() {
        tracing::error!(error = %error, "invalid gateway configuration");
        std::process::exit(1);
    }

    if let Err(error) = api_gateway::auth::jwt::init_jwt_secret() {
        tracing::error!(error = %error, "invalid gateway configuration");
        std::process::exit(1);
    }

    let db_conn = connect_or_exit("", db::USER_DEFAULT_MAX_CONNECTIONS).await;
    let agent_db = connect_or_exit("agent", db::AGENT_DEFAULT_MAX_CONNECTIONS).await;
    let agent_log_db = connect_or_exit("agent_log", db::AGENT_LOG_DEFAULT_MAX_CONNECTIONS).await;
    let log_db = connect_or_exit("log", db::LOG_DEFAULT_MAX_CONNECTIONS).await;
    shared::spawn_log_writer(log_receiver, log_db.clone());
    shared::observability::spawn_pool_gauges("default", db_conn.clone());
    shared::observability::spawn_pool_gauges("agent", agent_db.clone());
    shared::observability::spawn_pool_gauges("agent_log", agent_log_db.clone());
    shared::observability::spawn_pool_gauges("log", log_db);
    shared::observability::serve_metrics("127.0.0.1:9000").await;

    let default_org_id = match init::initialize_database(&db_conn).await {
        Ok(id) => id,
        Err(e) => {
            tracing::error!(error = %e, "failed to initialize database");
            std::process::exit(1);
        }
    };

    let site_env_db = db_conn.clone();
    shared::env_secrets::spawn_backfill("site_env", move || {
        let db = site_env_db.clone();
        async move { api_gateway::site_service::seal_legacy_env(&db).await }
    });

    let totp_db = db_conn.clone();
    shared::env_secrets::spawn_backfill("user_totp", move || {
        let db = totp_db.clone();
        async move { api_gateway::auth_service::seal_legacy_totp(&db).await }
    });

    let openbao = connect_openbao();
    let state = AppState {
        function_history: functions::history::History::start(db_conn.clone()),
        db_conn: db_conn.clone(),
        agent_db,
        agent_log_db,
        service_client: service_client::ServiceClient::new(),
        default_org_id,
        agent_stream_registry: routes::agent_stream::AgentStreamRegistry::new(),
        openbao: openbao.clone(),
        site_builder: site_client::SiteBuilder::from_environment(),
    };

    cache_sync::spawn(state.db_conn.clone());

    tracing::info!("starting log prune job");
    prune::spawn_log_prune_job(state.clone());
    idempotency::spawn_prune_job(state.db_conn.clone());

    vault_service::spawn_deletion_job(state.clone());
    vault_service::spawn_purge_job(state.clone());

    if let Err(error) = routes::sites::backfill_auto_domains(&state).await {
        tracing::warn!(error = %error, "auto domain backfill failed");
    }

    tracing::info!("starting ingress synchronization");
    ingress_sync::spawn(state.db_conn.clone());
    gateway_reconciler::spawn(state.clone());
    functions::spawn_warmer(state.clone());
    functions::jobs::spawn(state.clone());
    api_gateway::managed_services::spawn(state.clone());
    api_gateway::secret_rotation::spawn(state.clone());
    api_gateway::audit_forward::spawn(state.db_conn.clone());

    if let Err(error) = functions::listener::spawn(state.clone()).await {
        tracing::error!(error = %error, "failed to start function invoker");
        std::process::exit(1);
    }

    let router = routes::create_router(state.clone());
    #[cfg(debug_assertions)]
    let router = router.merge(
        SwaggerUi::new("/swagger-ui").url("/api-docs/openapi.json", api_gateway::ApiDoc::openapi()),
    );
    let internal_app = routes::create_internal_router().with_state(state.clone());
    let app = router.with_state(state);
    spawn_internal_listener(internal_app).await;

    let port = std::env::var("GATEWAY_PORT")
        .ok()
        .and_then(|p| p.parse::<u16>().ok())
        .unwrap_or(8000);
    let listen_addr = std::env::var("LISTEN_ADDR").unwrap_or_else(|_| "0.0.0.0".to_string());
    let addr: SocketAddr = format!("{}:{}", listen_addr, port).parse().unwrap();

    let tls_enabled =
        std::env::var("TLS_ENABLED").unwrap_or_else(|_| "true".to_string()) != "false";

    if tls_enabled {
        let config = tls::serving_config(openbao)
            .await
            .expect("failed to generate TLS config");
        spawn_registry_tunnel(&listen_addr, config.clone()).await;
        tracing::info!(version = env!("CARGO_PKG_VERSION"), addr = %addr, "listening (HTTPS)");
        axum_server::bind(addr)
            .acceptor(client_certificate::ClientCertificateAcceptor::new(config))
            .serve(app.into_make_service_with_connect_info::<SocketAddr>())
            .await
            .unwrap();
    } else {
        tracing::info!(version = env!("CARGO_PKG_VERSION"), addr = %addr, "listening (HTTP)");
        let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    }
}
