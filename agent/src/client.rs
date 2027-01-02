use crate::rbd;
use crate::rg_services::ServiceEndpoint;
use anyhow::{Context, Result};
use reqwest::header::{CONTENT_TYPE, ETAG, IF_NONE_MATCH};
use reqwest::{Client, ClientBuilder, Method, RequestBuilder, Response, StatusCode};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError, RwLock};
use tracing::warn;
use uuid::Uuid;

pub use csfx_agent_api::{
    ContainerStatus, HeartbeatRequest, HeartbeatResponse, IssueCertificateRequest,
    IssueCertificateResponse, RegisterRequest, RegisterResponse, RotateCertificateRequest,
    SignedRelease,
};

use crate::runtime::VolumeUsage;
use crate::system::SystemMetrics;

fn is_throttled(status: reqwest::StatusCode) -> bool {
    status == reqwest::StatusCode::TOO_MANY_REQUESTS
        || status == reqwest::StatusCode::SERVICE_UNAVAILABLE
}

#[derive(Debug)]
pub struct GatewayConfigRejected;

impl std::fmt::Display for GatewayConfigRejected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("gateway config request rejected by the control plane")
    }
}

impl std::error::Error for GatewayConfigRejected {}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct AssignedVolume {
    pub id: String,
    pub pool: String,
    pub image_name: String,
    pub status: String,
    #[serde(default)]
    pub size_gb: i64,
    #[serde(default)]
    pub node_local: bool,
}

#[derive(Debug, Serialize, Clone)]
pub struct WorkloadStatsUpdate {
    pub workload_id: String,
    pub cpu_usage_percent: Option<f64>,
    pub memory_usage_bytes: Option<i64>,
    pub network_rx_bytes: Option<i64>,
    pub network_tx_bytes: Option<i64>,
    pub volume_usage: Vec<VolumeUsage>,
}

#[derive(Debug, Serialize)]
struct WorkloadStatsRequest {
    stats: Vec<WorkloadStatsUpdate>,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct VolumeMount {
    pub volume_id: String,
    pub mount_path: String,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct AssignedWorkload {
    pub id: String,
    pub image: String,
    pub cpu_millicores: i32,
    pub memory_bytes: i64,
    #[serde(default)]
    pub cpu_limit_millicores: Option<i32>,
    #[serde(default)]
    pub memory_limit_bytes: Option<i64>,
    pub env_vars: Option<HashMap<String, String>>,
    #[serde(default, deserialize_with = "readable_ports")]
    pub ports: Option<Vec<crate::spec::PortMapping>>,
    pub volume_mounts: Option<Vec<VolumeMount>>,
    pub service_name: Option<String>,
    pub restart_policy: String,
    pub max_restarts: Option<i32>,
    pub resource_group_id: Option<String>,
    pub resource_group_cidr: Option<String>,
    #[serde(default)]
    pub restart_requested: bool,
    #[serde(default)]
    pub runtime_class: String,
    pub disk_bytes: i64,
    #[serde(default)]
    pub guest_ip: Option<String>,
    #[serde(default)]
    pub replaces_workload_id: Option<String>,
    #[serde(default)]
    pub env_unresolved: bool,
    #[serde(default)]
    pub vm_config: Option<crate::spec::VmConfig>,
    #[serde(default)]
    pub image_from_bucket: bool,
}

fn readable_ports<'de, D>(
    deserializer: D,
) -> Result<Option<Vec<crate::spec::PortMapping>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let Some(items) = Option::<Vec<serde_json::Value>>::deserialize(deserializer)? else {
        return Ok(None);
    };
    let ports = items
        .into_iter()
        .filter_map(|item| match serde_json::from_value(item) {
            Ok(port) => Some(port),
            Err(error) => {
                warn!(error = %error, "skipping unreadable port mapping");
                None
            }
        })
        .collect();
    Ok(Some(ports))
}

fn parse_workloads(items: Vec<serde_json::Value>) -> Result<Vec<AssignedWorkload>> {
    let mut workloads = Vec::with_capacity(items.len());
    let mut unreadable = Vec::new();
    for item in items {
        let workload_id = item
            .get("id")
            .and_then(|id| id.as_str())
            .map(str::to_string);
        match serde_json::from_value(item) {
            Ok(workload) => workloads.push(workload),
            Err(error) => {
                let workload_id = workload_id.unwrap_or_else(|| "unknown".to_string());
                warn!(workload_id = %workload_id, error = %error, "unreadable workload in assignment");
                unreadable.push(workload_id);
            }
        }
    }
    if !unreadable.is_empty() {
        anyhow::bail!(
            "unreadable workloads in assignment ids={}",
            unreadable.join(",")
        );
    }
    Ok(workloads)
}

#[derive(Debug, Deserialize, Clone)]
pub struct ResourceGroupPeer {
    pub agent_id: String,
    pub wg_public_key: String,
    pub wg_endpoint: String,
    pub wg_tunnel_ip: String,
    #[serde(default)]
    pub wg_listen_port: Option<u16>,
}

#[derive(Debug, Deserialize, Clone)]
pub struct ResourceGroupMember {
    pub agent_id: String,
    pub service_name: Option<String>,
    pub guest_ip: String,
}

#[derive(Debug, Deserialize, Clone)]
pub struct SiteService {
    pub service_name: String,
    pub address: String,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct VpnPeer {
    pub client_public_key: String,
    pub client_tunnel_ip: String,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct SitePeer {
    pub public_key: String,
    pub endpoint: Option<String>,
    pub allowed_ips: String,
}

#[cfg(test)]
pub(crate) fn install_test_crypto_provider() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

pub const PROTOCOL_VERSION: u32 = 1;
const PROTOCOL_HEADER: &str = "X-Csfx-Agent-Protocol";

fn client_builder() -> ClientBuilder {
    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert(PROTOCOL_HEADER, PROTOCOL_VERSION.into());
    Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .default_headers(headers)
}

pub(crate) fn build_http_client(ca_pem: Option<&str>) -> Result<Client> {
    let builder = match ca_pem {
        Some(pem) => {
            let tls = crate::pki::client_identity::client_config(pem)?;
            client_builder().tls_backend_preconfigured(tls)
        }
        None => client_builder(),
    };
    builder.build().context("Failed to build HTTP client")
}

#[derive(Debug, Deserialize)]
pub struct JoinPlan {
    pub etcd_name: String,
    pub etcd_initial_cluster: String,
    #[serde(default)]
    pub vip: Option<ClusterVip>,
    pub join_secret_id: String,
}

#[derive(Debug, Deserialize)]
pub struct ClusterVip {
    pub address: String,
    pub prefix_length: u8,
    pub router_id: u8,
}

pub async fn fetch_unverified_cluster_ca(gateway_url: &str) -> Result<String> {
    let response = client_builder()
        .tls_danger_accept_invalid_certs(true)
        .build()
        .context("Failed to build HTTP client")?
        .get(format!("{gateway_url}/api/setup/ca.crt"))
        .send()
        .await
        .context("Failed to fetch cluster CA")?;

    check_status(response, "fetch cluster CA")
        .await?
        .text()
        .await
        .context("Failed to read cluster CA")
}

#[derive(Debug, serde::Serialize)]
pub struct JournalEntry {
    pub level: String,
    pub unit: String,
    pub message: String,
    pub timestamp_micros: Option<i64>,
    pub occurrences: u64,
}

#[derive(serde::Serialize)]
struct JournalBatch<'a> {
    entries: &'a [JournalEntry],
}

pub struct ApiClient {
    client: RwLock<Client>,
    ca_pem: Option<String>,
    gateway_url: String,
    api_key: Option<String>,
    wg_public_key: String,
    wg_endpoint: Option<String>,
    mesh_peers: Mutex<Option<(String, Vec<ResourceGroupPeer>)>>,
}

impl ApiClient {
    pub fn new(
        gateway_url: String,
        wg_public_key: String,
        wg_endpoint: Option<String>,
        ca_pem: Option<&str>,
    ) -> Result<Self> {
        Ok(Self {
            client: RwLock::new(build_http_client(ca_pem)?),
            ca_pem: ca_pem.map(str::to_string),
            gateway_url,
            api_key: None,
            wg_public_key,
            wg_endpoint,
            mesh_peers: Mutex::new(None),
        })
    }

    pub fn with_api_key(mut self, api_key: String) -> Self {
        self.api_key = Some(api_key);
        self
    }

    pub fn gateway_url(&self) -> &str {
        &self.gateway_url
    }

    pub fn ca_pem(&self) -> Option<&str> {
        self.ca_pem.as_deref()
    }

    pub fn reconnect(&self) -> Result<()> {
        let client = build_http_client(self.ca_pem.as_deref())?;
        *self.client.write().unwrap_or_else(PoisonError::into_inner) = client;
        Ok(())
    }

    fn request(&self, method: Method, path: &str) -> RequestBuilder {
        let client = self
            .client
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let builder = client.request(method, format!("{}{}", self.gateway_url, path));
        match &self.api_key {
            Some(api_key) => builder.header("X-API-Key", api_key),
            None => builder,
        }
    }

    async fn send_checked(&self, builder: RequestBuilder, action: &str) -> Result<Response> {
        let response = builder
            .send()
            .await
            .with_context(|| format!("Failed to {action}"))?;
        check_status(response, action).await
    }

    async fn send_json<T: DeserializeOwned>(
        &self,
        builder: RequestBuilder,
        action: &str,
    ) -> Result<T> {
        self.send_checked(builder, action)
            .await?
            .json()
            .await
            .with_context(|| format!("Failed to parse {action} response"))
    }

    async fn get_json<T: DeserializeOwned>(&self, path: &str, action: &str) -> Result<T> {
        self.send_json(self.request(Method::GET, path), action)
            .await
    }

    pub async fn request_join_plan(&self) -> Result<JoinPlan> {
        let builder = self.request(Method::POST, "/api/cluster/masters/join");
        self.send_json(builder, "request master join plan").await
    }

    pub async fn fetch_cluster_vip(&self) -> Result<Option<ClusterVip>> {
        self.get_json("/api/cluster/masters/vip", "fetch cluster vip")
            .await
    }

    pub async fn promote_master(&self) -> Result<bool> {
        let response = self
            .request(Method::POST, "/api/cluster/masters/promote")
            .send()
            .await
            .context("Failed to request master promotion")?;
        if response.status() == reqwest::StatusCode::CONFLICT {
            return Ok(false);
        }
        check_status(response, "promote master").await?;
        Ok(true)
    }

    pub async fn issue_certificate(
        &self,
        agent_id: Uuid,
        request: &IssueCertificateRequest,
    ) -> Result<IssueCertificateResponse> {
        let path = format!("/api/registry/agents/{agent_id}/certificate");
        let builder = self.request(Method::POST, &path).json(request);
        self.send_json(builder, "issue certificate").await
    }

    pub async fn rotate_certificate(
        &self,
        agent_id: Uuid,
        request: &RotateCertificateRequest,
    ) -> Result<IssueCertificateResponse> {
        let path = format!("/api/registry/agents/{agent_id}/rotate-certificate");
        let builder = self.request(Method::POST, &path).json(request);
        self.send_json(builder, "rotate certificate").await
    }

    pub async fn register(&self, body: &RegisterRequest) -> Result<RegisterResponse> {
        loop {
            let response = self
                .request(Method::POST, "/api/registry/agents/register")
                .json(body)
                .send()
                .await
                .context("Failed to send registration request")?;

            if !is_throttled(response.status()) {
                return check_status(response, "register")
                    .await?
                    .json()
                    .await
                    .context("Failed to parse registration response");
            }
            wait_out_throttle(&response).await;
        }
    }

    pub async fn heartbeat(
        &self,
        agent_id: Uuid,
        container_statuses: Option<Vec<ContainerStatus>>,
        metrics: Option<SystemMetrics>,
    ) -> Result<HeartbeatResponse> {
        let body = HeartbeatRequest {
            container_statuses,
            metrics,
            wg_public_key: Some(self.wg_public_key.clone()),
            wg_endpoint: self.wg_endpoint.clone(),
            agent_version: Some(env!("CARGO_PKG_VERSION").to_string()),
            release_version: crate::update_watch::applied_version().await,
            kvm_capable: crate::system::is_kvm_capable(),
            ssh_host_key: crate::system::read_ssh_host_key(),
        };
        let path = format!("/api/registry/agents/{agent_id}/heartbeat");
        let builder = self.request(Method::POST, &path).json(&body);
        self.send_json(builder, "send heartbeat").await
    }

    pub async fn fetch_resource_group_members(
        &self,
        resource_group_id: &str,
    ) -> Result<Vec<ResourceGroupMember>> {
        let path = format!("/api/resource-groups/{resource_group_id}/members");
        self.get_json(&path, "fetch resource group members").await
    }

    pub async fn fetch_resource_group_site_services(
        &self,
        resource_group_id: &str,
    ) -> Result<Vec<SiteService>> {
        let path = format!("/api/resource-groups/{resource_group_id}/site-services");
        self.get_json(&path, "fetch resource group site services")
            .await
    }

    pub async fn fetch_service_endpoints(
        &self,
        resource_group_id: &str,
    ) -> Result<Vec<ServiceEndpoint>> {
        let path = format!("/api/resource-groups/{resource_group_id}/service-endpoints");
        self.get_json(&path, "fetch service endpoints").await
    }

    pub async fn fetch_resource_group_peers(
        &self,
        resource_group_id: &str,
    ) -> Result<Vec<ResourceGroupPeer>> {
        let path = format!("/api/resource-groups/{resource_group_id}/peers");
        self.get_json(&path, "fetch resource group peers").await
    }

    pub async fn report_resource_group_wg_port(
        &self,
        resource_group_id: &str,
        port: u16,
    ) -> Result<()> {
        let path = format!("/api/resource-groups/{resource_group_id}/wg-port");
        let builder = self
            .request(Method::PUT, &path)
            .json(&serde_json::json!({ "port": port }));
        self.send_checked(builder, "report resource group wireguard port")
            .await
            .map(drop)
    }

    pub async fn fetch_gateway_config(
        &self,
        resource_group_id: &str,
        gateway_id: &str,
        source_workload_id: &str,
    ) -> Result<serde_json::Value> {
        let path = format!("/api/resource-groups/{resource_group_id}/gateways/{gateway_id}/config");
        let response = self
            .request(Method::GET, &path)
            .query(&[("source_workload_id", source_workload_id)])
            .send()
            .await
            .context("Failed to fetch ingress gateway config")?;
        if response.status() == reqwest::StatusCode::FORBIDDEN {
            return Err(GatewayConfigRejected.into());
        }
        check_status(response, "fetch ingress gateway config")
            .await?
            .json()
            .await
            .context("Failed to parse ingress gateway config response")
    }

    pub async fn forward_traces(
        &self,
        resource_group_id: &str,
        source_workload_id: &str,
        body: axum::body::Bytes,
    ) -> Result<StatusCode> {
        let path = format!("/api/resource-groups/{resource_group_id}/traces");
        let response = self
            .request(Method::POST, &path)
            .query(&[("source_workload_id", source_workload_id)])
            .header(CONTENT_TYPE, crate::trace_relay::PROTOBUF)
            .body(body)
            .send()
            .await
            .context("Failed to forward trace export")?;
        Ok(response.status())
    }

    pub async fn fetch_mesh_peers(&self) -> Result<Vec<ResourceGroupPeer>> {
        let known = self
            .mesh_peers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        let mut builder = self.request(Method::GET, "/api/agents/mesh-peers");
        if let Some((etag, _)) = &known {
            builder = builder.header(IF_NONE_MATCH, etag);
        }
        let response = builder.send().await.context("Failed to fetch mesh peers")?;
        if let (StatusCode::NOT_MODIFIED, Some((_, peers))) = (response.status(), known) {
            return Ok(peers);
        }
        let etag = response
            .headers()
            .get(ETAG)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let peers: Vec<ResourceGroupPeer> = check_status(response, "fetch mesh peers")
            .await?
            .json()
            .await
            .context("Failed to parse fetch mesh peers response")?;
        *self
            .mesh_peers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) =
            etag.map(|etag| (etag, peers.clone()));
        Ok(peers)
    }

    pub async fn fetch_resource_group_vpn_peers(
        &self,
        resource_group_id: &str,
    ) -> Result<Vec<VpnPeer>> {
        let path = format!("/api/resource-groups/{resource_group_id}/vpn-peers");
        self.get_json(&path, "fetch resource group vpn peers").await
    }

    pub async fn fetch_resource_group_site_peers(
        &self,
        resource_group_id: &str,
    ) -> Result<Vec<SitePeer>> {
        let path = format!("/api/resource-groups/{resource_group_id}/site-peers");
        self.get_json(&path, "fetch resource group site peers")
            .await
    }

    pub async fn fetch_active_resource_group_ids(&self) -> Result<Vec<String>> {
        self.get_json(
            "/api/resource-groups/agent/active-ids",
            "fetch active resource group ids",
        )
        .await
    }

    pub async fn fetch_assigned_workloads(&self) -> Result<Vec<AssignedWorkload>> {
        let items: Vec<serde_json::Value> = self
            .get_json("/api/agents/self/workloads", "fetch workloads")
            .await?;
        parse_workloads(items)
    }

    pub async fn push_workload_stats(&self, stats: Vec<WorkloadStatsUpdate>) -> Result<()> {
        if stats.is_empty() {
            return Ok(());
        }
        let builder = self
            .request(Method::POST, "/api/agents/self/workloads/stats")
            .json(&WorkloadStatsRequest { stats });
        self.send_checked(builder, "push workload stats")
            .await
            .map(drop)
    }

    pub async fn push_logs(&self, entries: &[JournalEntry]) -> Result<Option<std::time::Duration>> {
        let action = "push logs";
        let builder = self
            .request(Method::POST, "/api/agents/self/logs")
            .json(&JournalBatch { entries });
        let response = builder
            .send()
            .await
            .with_context(|| format!("Failed to {action}"))?;
        if is_throttled(response.status()) {
            return Ok(Some(throttle_delay(&response)));
        }
        check_status(response, action).await.map(|_| None)
    }

    pub async fn ack_workload_restart(&self, workload_id: &str) -> Result<()> {
        let path = format!("/api/agents/self/workloads/{workload_id}/restart-ack");
        self.send_checked(self.request(Method::POST, &path), "ack workload restart")
            .await
            .map(drop)
    }

    pub async fn fetch_registry_token(&self, repository: &str) -> Result<String> {
        #[derive(Deserialize)]
        struct PullToken {
            token: String,
        }
        let builder = self
            .request(Method::POST, "/api/agents/self/registry-token")
            .json(&serde_json::json!({ "repository": repository }));
        let issued: PullToken = self.send_json(builder, "fetch registry token").await?;
        Ok(issued.token)
    }

    pub async fn fetch_ceph_key(&self) -> Result<rbd::NodeKey> {
        let action = "fetch ceph key";
        let request = self.request(Method::POST, "/api/agents/self/ceph-key");
        let response = self.send_checked(request, action).await?;
        response.json().await.context("Invalid ceph key reply")
    }

    pub async fn report_storage(&self, report: &csfx_agent_api::ceph::StorageReport) -> Result<()> {
        let builder = self
            .request(Method::PUT, "/api/agents/self/storage")
            .json(report);
        self.send_checked(builder, "report storage").await.map(drop)
    }

    pub async fn fetch_ceph_plan(&self) -> Result<Option<csfx_agent_api::ceph::CephNodePlan>> {
        let request = self.request(Method::GET, "/api/agents/self/ceph");
        let response = self.send_checked(request, "fetch ceph plan").await?;
        if response.status() == reqwest::StatusCode::NO_CONTENT {
            return Ok(None);
        }
        response.json().await.map(Some).context("Invalid ceph plan")
    }

    pub async fn fetch_assigned_volumes(&self) -> Result<Vec<AssignedVolume>> {
        let all: Vec<AssignedVolume> = self
            .get_json("/api/agents/self/volumes", "fetch volumes")
            .await?;
        Ok(all.into_iter().filter(|v| v.status == "in_use").collect())
    }
}

async fn check_status(response: Response, action: &str) -> Result<Response> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let body = response.text().await.unwrap_or_default();
    anyhow::bail!("Failed to {action} status={status} {body}")
}

fn throttle_delay(response: &Response) -> std::time::Duration {
    let retry_after = response
        .headers()
        .get("Retry-After")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(60);
    let delay = crate::backoff::retry_after_delay(retry_after);
    warn!(
        retry_after,
        delay_ms = delay.as_millis() as u64,
        "Request rate-limited"
    );
    delay
}

async fn wait_out_throttle(response: &Response) {
    tokio::time::sleep(throttle_delay(response)).await;
}

#[cfg(test)]
mod tests;
