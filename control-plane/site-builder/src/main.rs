use anyhow::Context;
use site_builder::{builds, config, edge, registry, scheduler, server, usage};
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;
use tracing_subscriber::EnvFilter;

const REAP_INTERVAL: Duration = Duration::from_secs(60);
const USAGE_FLUSH_INTERVAL: Duration = Duration::from_secs(60);
const USAGE_PRUNE_EVERY: u32 = 1440;

fn spawn_reaper(builds: Arc<builds::Builds>) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(REAP_INTERVAL);
        loop {
            tick.tick().await;
            if let Err(error) = builds.reap_stale().await {
                tracing::error!(error = %error, "stale build cleanup failed");
            }
        }
    });
}

fn spawn_edge_warmer(builds: Arc<builds::Builds>, edge: Arc<edge::Edge>) {
    let mut ready = builds.subscribe_ready();
    tokio::spawn(async move {
        loop {
            match ready.recv().await {
                Ok(deployment_id) => edge.warm(deployment_id).await,
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
            }
        }
    });
}

fn spawn_usage_flusher(edge: Arc<edge::Edge>, db: sea_orm::DatabaseConnection) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(USAGE_FLUSH_INTERVAL);
        let mut flushes: u32 = 0;
        loop {
            tick.tick().await;
            edge.flush_usage().await;
            flushes = flushes.wrapping_add(1);
            if flushes.is_multiple_of(USAGE_PRUNE_EVERY) {
                if let Err(error) = usage::prune_old(&db).await {
                    tracing::warn!(error = %error, "usage pruning failed");
                }
            }
        }
    });
}

async fn listen(
    router: axum::Router,
    address: SocketAddr,
    name: &'static str,
) -> anyhow::Result<()> {
    let listener = tokio::net::TcpListener::bind(address)
        .await
        .with_context(|| format!("failed to bind {name} on {address}"))?;
    tracing::info!(listener = name, address = %address, "listening");
    axum::serve(listener, router).await?;
    Ok(())
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    rustls::crypto::ring::default_provider()
        .install_default()
        .map_err(|_| anyhow::anyhow!("failed to install crypto provider"))?;
    dotenvy::dotenv().ok();
    shared::internal_auth::start().map_err(anyhow::Error::msg)?;
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .init();

    let config = Arc::new(config::Config::from_environment()?);
    shared::env_secrets::init()?;
    let db = shared::establish_connection().await?;
    shared::observability::spawn_pool_gauges("default", db.clone());
    shared::observability::serve_metrics("127.0.0.1:9007").await;
    let scheduler = scheduler::SchedulerClient::new(&config.scheduler_url)?;
    let registry_keys = Arc::new(registry::keys::load_or_create(&db).await?);
    let registry_client = match config.registry.as_deref() {
        Some(registry) => Some(registry::client::RegistryClient::new(
            registry,
            config.registry_insecure,
            registry_keys.clone(),
        )?),
        None => None,
    };
    let builds = Arc::new(builds::Builds::new(
        db.clone(),
        config.clone(),
        scheduler,
        registry_client,
    ));
    spawn_reaper(builds.clone());
    let warm_source = builds.clone();

    let registry_state = registry::RegistryState {
        db: db.clone(),
        config: config.clone(),
        keys: registry_keys,
    };
    let control_app = shared::observability::instrument(
        server::control_router(builds).merge(registry::router(registry_state)),
    );
    let control = listen(
        control_app,
        SocketAddr::new(config.listen_address, config.port),
        "control",
    );
    let edge_state = Arc::new(edge::Edge::new(db.clone()));
    spawn_edge_warmer(warm_source, edge_state.clone());
    spawn_usage_flusher(edge_state.clone(), db);
    let edge = listen(
        server::edge_router(edge_state),
        SocketAddr::from((Ipv4Addr::UNSPECIFIED, config.edge_port)),
        "edge",
    );
    tokio::try_join!(control, edge)?;
    Ok(())
}
