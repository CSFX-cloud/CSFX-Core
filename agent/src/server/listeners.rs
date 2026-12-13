use anyhow::{Context, Result};
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use tracing::{debug, info, warn};

use super::{guest_router, management_router, serve, ServerState};

const RETRY_INTERVAL: Duration = Duration::from_secs(5);

pub async fn run(state: ServerState, port: u16, management: Option<IpAddr>) -> Result<()> {
    let guests = tokio::spawn(serve_guests(state.clone(), port));
    let Some(address) = management else {
        warn!("No management address, serving resource group guests only");
        return guests.await.context("Guest listener task failed");
    };
    let listener = bind_when_available(SocketAddr::new(address, port)).await;
    info!(address = %address, port, "csfx-agent management listener ready");
    serve(listener, management_router(state)).await
}

async fn bind_when_available(address: SocketAddr) -> TcpListener {
    loop {
        match TcpListener::bind(address).await {
            Ok(listener) => return listener,
            Err(e) => warn!(address = %address, error = %e, "Waiting for the management address"),
        }
        tokio::time::sleep(RETRY_INTERVAL).await;
    }
}

async fn serve_guests(state: ServerState, port: u16) {
    let mut listeners = HashMap::new();
    loop {
        let gateways = crate::rg_network::gateway_addresses().await;
        reconcile(&mut listeners, &gateways, port, &state).await;
        tokio::time::sleep(RETRY_INTERVAL).await;
    }
}

async fn reconcile(
    listeners: &mut HashMap<IpAddr, JoinHandle<Result<()>>>,
    gateways: &[IpAddr],
    port: u16,
    state: &ServerState,
) {
    let finished: Vec<IpAddr> = listeners
        .iter()
        .filter(|(_, task)| task.is_finished())
        .map(|(address, _)| *address)
        .collect();
    for address in finished {
        if let Some(task) = listeners.remove(&address) {
            let outcome = task.await;
            warn!(address = %address, outcome = ?outcome, "Guest listener stopped");
        }
    }
    listeners.retain(|address, task| {
        let keep = gateways.contains(address);
        if !keep {
            task.abort();
        }
        keep
    });
    for &address in gateways {
        if listeners.contains_key(&address) {
            continue;
        }
        match TcpListener::bind((address, port)).await {
            Ok(listener) => {
                info!(address = %address, port, "csfx-agent guest listener ready");
                let task = tokio::spawn(serve(listener, guest_router(state.clone())));
                listeners.insert(address, task);
            }
            Err(e) => debug!(address = %address, error = %e, "Guest listener not bound yet"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    #[tokio::test]
    async fn guest_listeners_follow_the_bridge_gateways() {
        let state = crate::server::tests::state();
        let gateway = IpAddr::V4(Ipv4Addr::LOCALHOST);
        let mut listeners = HashMap::new();

        reconcile(&mut listeners, &[gateway], 0, &state).await;
        assert!(listeners.contains_key(&gateway));

        reconcile(&mut listeners, &[], 0, &state).await;
        assert!(listeners.is_empty());
    }
}
