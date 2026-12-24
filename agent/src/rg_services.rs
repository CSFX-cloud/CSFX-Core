use anyhow::Result;
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::{Arc, LazyLock};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{Mutex, Semaphore};
use tokio::task::JoinSet;
use tokio::time::{interval, timeout};
use tracing::warn;

use crate::nftables::services::{removal_script, script, Listener, VirtualService};
use crate::spec::{fnv1a32, rg_bridge_iface_name};
use crate::wireguard::rg_interface_name;
use crate::{cmd, nftables};

const PROBE_INTERVAL: Duration = Duration::from_secs(3);
const PROBE_TIMEOUT: Duration = Duration::from_secs(2);
const FAILURES_UNTIL_UNHEALTHY: u8 = 2;
const MAX_CONCURRENT_PROBES: usize = 64;
const STATUS_PREFIX_LENGTH: usize = 12;

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ServicePort {
    pub port: u16,
    pub target_port: u16,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ServiceEndpoint {
    pub name: String,
    pub vip: Ipv4Addr,
    pub ports: Vec<ServicePort>,
    pub health_path: Option<String>,
    pub backends: Vec<Ipv4Addr>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Probe {
    target: SocketAddr,
    path: Option<String>,
}

#[derive(Default)]
struct Registry {
    groups: HashMap<String, Vec<ServiceEndpoint>>,
    failures: HashMap<Probe, u8>,
    applied: HashMap<String, Vec<VirtualService>>,
}

static REGISTRY: LazyLock<Mutex<Registry>> = LazyLock::new(Mutex::default);

fn probe_for(endpoint: &ServiceEndpoint, port: &ServicePort, backend: Ipv4Addr) -> Probe {
    Probe {
        target: SocketAddr::from((backend, port.target_port)),
        path: endpoint.health_path.clone(),
    }
}

fn virtual_services(
    endpoints: &[ServiceEndpoint],
    failures: &HashMap<Probe, u8>,
) -> Vec<VirtualService> {
    let healthy = |probe: Probe| {
        failures
            .get(&probe)
            .is_none_or(|count| *count < FAILURES_UNTIL_UNHEALTHY)
    };
    endpoints
        .iter()
        .map(|endpoint| VirtualService {
            vip: endpoint.vip,
            listeners: endpoint
                .ports
                .iter()
                .map(|port| Listener {
                    port: port.port,
                    target_port: port.target_port,
                    backends: endpoint
                        .backends
                        .iter()
                        .copied()
                        .filter(|backend| healthy(probe_for(endpoint, port, *backend)))
                        .collect(),
                })
                .collect(),
        })
        .collect()
}

fn probes(groups: &HashMap<String, Vec<ServiceEndpoint>>) -> HashSet<Probe> {
    groups
        .values()
        .flatten()
        .flat_map(|endpoint| {
            endpoint.ports.iter().flat_map(move |port| {
                endpoint
                    .backends
                    .iter()
                    .map(move |backend| probe_for(endpoint, port, *backend))
            })
        })
        .collect()
}

fn chain_tag(resource_group_id: &str) -> String {
    format!("{:08x}", fnv1a32(resource_group_id))
}

async fn apply_group(registry: &mut Registry, group_id: &str) -> Result<()> {
    let endpoints = registry.groups.get(group_id).cloned().unwrap_or_default();
    let desired = virtual_services(&endpoints, &registry.failures);
    if registry.applied.get(group_id) == Some(&desired) {
        return Ok(());
    }
    let bridge = rg_bridge_iface_name(group_id);
    for service in &desired {
        cmd::ip(&[
            "addr",
            "replace",
            &format!("{}/32", service.vip),
            "dev",
            &bridge,
        ])
        .await?;
    }
    nftables::apply_script(&script(
        &chain_tag(group_id),
        &ingress_of(group_id),
        &desired,
    ))
    .await?;
    release_dropped_vips(registry.applied.get(group_id), &desired, &bridge).await;
    registry.applied.insert(group_id.to_string(), desired);
    Ok(())
}

async fn release_dropped_vips(
    previous: Option<&Vec<VirtualService>>,
    desired: &[VirtualService],
    bridge: &str,
) {
    for old in previous.into_iter().flatten() {
        if desired.iter().any(|service| service.vip == old.vip) {
            continue;
        }
        let address = format!("{}/32", old.vip);
        if let Err(error) = cmd::ip(&["addr", "del", &address, "dev", bridge]).await {
            warn!(vip = %old.vip, error = %error, "failed to release service address");
        }
    }
}

pub async fn update(group_id: &str, endpoints: Vec<ServiceEndpoint>) -> Result<()> {
    let mut registry = REGISTRY.lock().await;
    if endpoints.is_empty() && !registry.applied.contains_key(group_id) {
        registry.groups.remove(group_id);
        return Ok(());
    }
    registry.groups.insert(group_id.to_string(), endpoints);
    apply_group(&mut registry, group_id).await
}

pub async fn retain(group_ids: &[String]) {
    let mut registry = REGISTRY.lock().await;
    let stale: Vec<String> = registry
        .applied
        .keys()
        .filter(|group| !group_ids.contains(group))
        .cloned()
        .collect();
    for group in stale {
        if let Err(error) = nftables::apply_script(&removal_script(&chain_tag(&group))).await {
            warn!(resource_group_id = %group, error = %error, "failed to remove service rules");
            continue;
        }
        let previous = registry.applied.remove(&group);
        release_dropped_vips(previous.as_ref(), &[], &rg_bridge_iface_name(&group)).await;
    }
    registry.groups.retain(|group, _| group_ids.contains(group));
}

fn ingress_of(group_id: &str) -> [String; 2] {
    [rg_bridge_iface_name(group_id), rg_interface_name(group_id)]
}

pub async fn records(group_id: &str) -> Vec<(String, String)> {
    let registry = REGISTRY.lock().await;
    let endpoints = registry.groups.get(group_id).into_iter().flatten();
    endpoints
        .map(|endpoint| (endpoint.name.clone(), endpoint.vip.to_string()))
        .collect()
}

async fn http_is_healthy(mut stream: TcpStream, path: &str) -> bool {
    let request = format!("GET {path} HTTP/1.0\r\nHost: service\r\nConnection: close\r\n\r\n");
    if stream.write_all(request.as_bytes()).await.is_err() {
        return false;
    }
    let mut status = [0u8; STATUS_PREFIX_LENGTH];
    if stream.read_exact(&mut status).await.is_err() {
        return false;
    }
    status.starts_with(b"HTTP/") && matches!(status[9], b'2' | b'3')
}

async fn is_healthy(probe: &Probe) -> bool {
    let attempt = async {
        let Ok(stream) = TcpStream::connect(probe.target).await else {
            return false;
        };
        match &probe.path {
            Some(path) => http_is_healthy(stream, path).await,
            None => true,
        }
    };
    timeout(PROBE_TIMEOUT, attempt).await.unwrap_or(false)
}

async fn probe_all(targets: HashSet<Probe>) -> Vec<(Probe, bool)> {
    let limit = Arc::new(Semaphore::new(MAX_CONCURRENT_PROBES));
    let mut running: JoinSet<(Probe, bool)> = targets
        .into_iter()
        .map(|probe| (probe, limit.clone()))
        .map(|(probe, limit)| async move {
            let _permit = limit.acquire_owned().await;
            let healthy = is_healthy(&probe).await;
            (probe, healthy)
        })
        .collect();
    let mut results = Vec::new();
    while let Some(joined) = running.join_next().await {
        if let Ok(result) = joined {
            results.push(result);
        }
    }
    results
}

fn record(failures: &mut HashMap<Probe, u8>, results: Vec<(Probe, bool)>) {
    let previous = std::mem::take(failures);
    for (probe, healthy) in results {
        if !healthy {
            let count = previous.get(&probe).copied().unwrap_or_default();
            failures.insert(probe, count.saturating_add(1));
        }
    }
}

async fn check_once() {
    let targets = probes(&REGISTRY.lock().await.groups);
    let results = probe_all(targets).await;
    let mut registry = REGISTRY.lock().await;
    record(&mut registry.failures, results);
    let groups: Vec<String> = registry.groups.keys().cloned().collect();
    for group in groups {
        if let Err(error) = apply_group(&mut registry, &group).await {
            warn!(resource_group_id = %group, error = %error, "failed to apply service rules");
        }
    }
}

pub fn spawn_health_checks() {
    tokio::spawn(async {
        let mut tick = interval(PROBE_INTERVAL);
        loop {
            tick.tick().await;
            check_once().await;
        }
    });
}

#[cfg(test)]
mod tests;
