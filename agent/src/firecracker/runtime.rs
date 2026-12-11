use anyhow::{Context, Result};
use serde_json::json;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use tokio::process::Command;
use tokio::sync::Mutex;
use tracing::{debug, info, warn};

use crate::cgroup_stats::{read_cpu_usage_percent, read_memory_usage_bytes, service_cgroup_path};
use crate::firecracker::api::FirecrackerApiClient;
use crate::firecracker::rootfs::RootfsBuilder;
use crate::firecracker::site_registry::SiteRegistry;
use crate::rg_dns_process::RgDnsProcessSupervisor;
use crate::runtime::{ExecSession, LogStream};
use crate::spec::WorkloadSpec;
use crate::vm_host::{self, process_gid, process_uid};
use boot::boot_vm;
use vsock::{connect_guest_vsock, read_volume_usage, vsock_log_stream};

mod boot;
mod vsock;

const JAILER_BASE_DIR: &str = "/var/lib/csfx-agent/firecracker";
const GUEST_KERNEL_PATH: &str = "/var/lib/csfx-agent/vmlinux";
const GUEST_CID_BASE: u32 = 1000;
const CGROUP_PARENT: &str = "csfx-firecracker";
const BYTES_PER_MIB: i64 = 1024 * 1024;
const MIN_MEMORY_MIB: i64 = 128;
const DEFAULT_FIRECRACKER_BIN_PATH: &str = "/usr/bin/firecracker";
const API_SOCKET_NAME: &str = "firecracker.socket";
const METRICS_FILE_NAME: &str = "metrics.fifo";
const JAIL_KERNEL_NAME: &str = "vmlinux";
const JAIL_ROOTFS_NAME: &str = "rootfs.ext4";
const GRACEFUL_STOP_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(40);
const JAILER_APPEAR_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);
const JAILER_POLL_MIN_INTERVAL: std::time::Duration = std::time::Duration::from_millis(20);
const JAILER_POLL_MAX_INTERVAL: std::time::Duration = std::time::Duration::from_millis(500);
const GRACEFUL_STOP_POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(250);

fn firecracker_bin_path() -> String {
    std::env::var("CSFX_FIRECRACKER_BIN_PATH")
        .unwrap_or_else(|_| DEFAULT_FIRECRACKER_BIN_PATH.to_string())
}

fn next_free_cid_on_host() -> u32 {
    let output = std::process::Command::new("ip")
        .args(["tuntap", "show"])
        .output();

    let Ok(output) = output else {
        return GUEST_CID_BASE;
    };

    let stdout = String::from_utf8_lossy(&output.stdout);
    let max_cid = stdout
        .lines()
        .filter_map(|line| line.split(':').next())
        .filter_map(|name| name.strip_prefix("fctap"))
        .filter_map(|cid| cid.parse::<u32>().ok())
        .max();

    match max_cid {
        Some(cid) => cid + 1,
        None => GUEST_CID_BASE,
    }
}

const LEGACY_JAILER_ID_LEN: usize = 8;

fn jailer_id_for(workload_id: &str) -> String {
    workload_id.chars().filter(|c| *c != '-').collect()
}

fn legacy_jailer_id(workload_id: &str) -> String {
    jailer_id_for(workload_id)
        .chars()
        .take(LEGACY_JAILER_ID_LEN)
        .collect()
}

fn chroot_dir_for(workload_id: &str) -> PathBuf {
    let current = PathBuf::from(JAILER_BASE_DIR).join(jailer_id_for(workload_id));
    let legacy = PathBuf::from(JAILER_BASE_DIR).join(legacy_jailer_id(workload_id));
    if !current.exists() && legacy.exists() {
        return legacy;
    }
    current
}

fn jailer_id_in(chroot_dir: &Path) -> String {
    chroot_dir
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_default()
}

fn jailer_chroot_base_dir(chroot_dir: &Path) -> PathBuf {
    chroot_dir.join("jail")
}

fn jailer_vm_root_dir(chroot_dir: &Path, jailer_id: &str) -> PathBuf {
    let firecracker_bin_name = Path::new(&firecracker_bin_path())
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| "firecracker".to_string());

    jailer_chroot_base_dir(chroot_dir)
        .join(firecracker_bin_name)
        .join(jailer_id)
        .join("root")
}

struct VmHandle {
    workload_id: String,
    jailer_pid: u32,
    chroot_dir: PathBuf,
    tap_device: String,
    vsock_cid: u32,
    resource_group_id: Option<String>,
    cgroup_path: PathBuf,
    metrics_path: PathBuf,
    previous_cpu_sample: Arc<Mutex<Option<(std::time::Instant, u64)>>>,
}

struct GuestNetwork {
    ip: String,
    prefix: String,
    gateway: Option<String>,
    dns: Option<String>,
    search: String,
}

pub struct FirecrackerRuntime {
    wg_private_key_b64: String,
    local_state: Arc<crate::local_state::LocalState>,
    dns_supervisor: RgDnsProcessSupervisor,
    rg_dns_registry: Arc<crate::rg_dns::RgDnsRegistry>,
    handles: Mutex<HashMap<String, VmHandle>>,
    next_cid: Mutex<u32>,
    reconciled: AtomicBool,
    site_registry: Option<SiteRegistry>,
}

impl FirecrackerRuntime {
    pub fn new(
        wg_private_key_b64: String,
        local_state: Arc<crate::local_state::LocalState>,
        rg_dns_registry: Arc<crate::rg_dns::RgDnsRegistry>,
        site_registry: Option<SiteRegistry>,
    ) -> Self {
        Self {
            wg_private_key_b64,
            local_state,
            dns_supervisor: RgDnsProcessSupervisor::new(),
            rg_dns_registry,
            handles: Mutex::new(HashMap::new()),
            next_cid: Mutex::new(next_free_cid_on_host()),
            reconciled: AtomicBool::new(false),
            site_registry,
        }
    }

    pub async fn reconcile_once(&self) -> Vec<(String, String)> {
        vm_host::recover_once(self, &self.reconciled, "microvm").await
    }

    async fn ensure_rg_network(
        &self,
        resource_group_id: &str,
        resource_group_cidr: Option<&str>,
    ) -> Result<String> {
        let iface = crate::rg_network::ensure_group(
            &self.local_state,
            resource_group_id,
            resource_group_cidr,
            &self.wg_private_key_b64,
            &self.rg_dns_registry,
        )
        .await?;

        if let Some(cidr) = resource_group_cidr {
            self.dns_supervisor
                .ensure_running(resource_group_id, cidr)
                .await
                .context("Failed to ensure resource group dns process")?;
        }

        Ok(iface)
    }

    async fn allocate_cid(&self) -> u32 {
        let mut next = self.next_cid.lock().await;
        let handles = self.handles.lock().await;

        let mut cid = *next;
        while handles.values().any(|h| h.vsock_cid == cid) {
            cid += 1;
        }

        *next = cid + 1;
        cid
    }

    pub async fn ensure_group_dns(&self, resource_group_id: &str, cidr: &str) -> Result<()> {
        self.dns_supervisor
            .ensure_running(resource_group_id, cidr)
            .await
    }

    pub async fn check_dns_liveness(&self) {
        self.dns_supervisor.check_liveness().await;
    }

    pub async fn teardown_rg_network(&self, resource_group_id: &str) -> Result<()> {
        self.dns_supervisor.stop(resource_group_id).await;
        crate::rg_network::teardown_group(&self.local_state, resource_group_id).await
    }
}

#[async_trait::async_trait]
impl crate::runtime::Runtime for FirecrackerRuntime {
    async fn start_workload(&self, spec: &WorkloadSpec) -> Result<String> {
        debug!(workload_id = %spec.workload_id, image = %spec.image, stage = "start_workload", "Starting workload deploy");

        let rootfs_builder = RootfsBuilder::new(self.site_registry.clone());
        let rootfs_path = rootfs_builder.ensure_rootfs(&spec.image).await?;
        debug!(workload_id = %spec.workload_id, path = ?rootfs_path, stage = "rootfs_ready", "Rootfs image ready for boot");

        let jailer_id = jailer_id_for(&spec.workload_id);
        let chroot_dir = PathBuf::from(JAILER_BASE_DIR).join(&jailer_id);
        tokio::fs::create_dir_all(&chroot_dir)
            .await
            .context("Failed to create jailer chroot directory")?;

        let vsock_cid = self.allocate_cid().await;
        let tap_device = format!("fctap{}", vsock_cid);
        let vm_root_dir = jailer_vm_root_dir(&chroot_dir, &jailer_id);
        let api_socket_host_path = vm_root_dir
            .join(API_SOCKET_NAME)
            .to_string_lossy()
            .to_string();
        debug!(
            workload_id = %spec.workload_id,
            jailer_id = %jailer_id,
            vsock_cid = vsock_cid,
            tap_device = %tap_device,
            stage = "jailer_prepared",
            "Jailer chroot and vsock cid allocated"
        );

        let bridge_iface = match &spec.resource_group_id {
            Some(resource_group_id) => Some(
                self.ensure_rg_network(resource_group_id, spec.resource_group_cidr.as_deref())
                    .await?,
            ),
            None => None,
        };
        debug!(
            workload_id = %spec.workload_id,
            bridge_iface = ?bridge_iface,
            stage = "rg_network_ready",
            "Resource group network resolved"
        );

        let guest_network = match (&spec.resource_group_id, &spec.resource_group_cidr) {
            (Some(resource_group_id), Some(cidr)) => {
                let ip = crate::rg_ipam::allocate(
                    resource_group_id,
                    cidr,
                    &spec.workload_id,
                    spec.guest_ip.as_deref(),
                )
                .await
                .context("Failed to allocate resource group ip address")?;
                let prefix = crate::spec::cidr_prefix(cidr);
                let gateway = crate::spec::second_host_ip(cidr);
                let dns = crate::spec::second_host_ip(cidr);
                Some(GuestNetwork {
                    ip,
                    prefix,
                    gateway,
                    dns,
                    search: crate::rg_dns::zone_name(resource_group_id),
                })
            }
            _ => None,
        };
        debug!(
            workload_id = %spec.workload_id,
            guest_ip = ?guest_network.as_ref().map(|n| n.ip.clone()),
            stage = "guest_network_ready",
            "Guest network configuration resolved"
        );

        let jailer_uid = process_uid();

        let jailer_pid =
            spawn_jailer(&jailer_id, &chroot_dir, API_SOCKET_NAME, jailer_uid, spec).await?;
        debug!(
            workload_id = %spec.workload_id,
            jailer_pid = jailer_pid,
            jailer_uid = jailer_uid,
            stage = "jailer_spawned",
            "Jailer process spawned"
        );

        let boot_result = boot_vm(
            &vm_root_dir,
            &rootfs_path,
            &tap_device,
            vsock_cid,
            &api_socket_host_path,
            bridge_iface.as_deref(),
            spec,
            guest_network.as_ref(),
            jailer_uid,
        )
        .await;

        let metrics_path = if let Err(e) = boot_result {
            debug!(workload_id = %spec.workload_id, error = %e, stage = "boot_vm_failed", "Firecracker boot failed, aborting jailer");
            abort_failed_jailer(&jailer_id, &tap_device).await;
            return Err(e);
        } else {
            debug!(workload_id = %spec.workload_id, stage = "boot_vm_ok", "Firecracker boot succeeded");
            vm_root_dir.join(METRICS_FILE_NAME)
        };

        let guest_ip = guest_network.as_ref().map(|net| net.ip.clone());

        let sidecar = VmSidecarMetadata {
            workload_id: spec.workload_id.clone(),
            vsock_cid,
            tap_device: tap_device.clone(),
            jailer_uid,
            resource_group_id: spec.resource_group_id.clone(),
            guest_ip: guest_ip.clone(),
        };
        vm_host::write_sidecar(&chroot_dir, &sidecar)
            .await
            .context("Failed to write vm sidecar metadata")?;

        if let Some(guest_ip) = &guest_ip {
            debug!(workload_id = %spec.workload_id, guest_ip = %guest_ip, stage = "port_dnat", "Applying port forwarding rules");
            if let Err(e) = apply_port_dnat(&spec.workload_id, guest_ip, spec).await {
                warn!(workload_id = %spec.workload_id, error = %e, "Failed to apply port forwarding");
            }
        }

        self.handles.lock().await.insert(
            spec.workload_id.clone(),
            VmHandle {
                workload_id: spec.workload_id.clone(),
                jailer_pid,
                cgroup_path: cgroup_path_for(&jailer_id),
                metrics_path,
                chroot_dir,
                tap_device,
                vsock_cid,
                resource_group_id: spec.resource_group_id.clone(),
                previous_cpu_sample: Arc::default(),
            },
        );

        info!(workload_id = %spec.workload_id, vsock_cid = vsock_cid, "Firecracker microVM started");

        Ok(spec.workload_id.clone())
    }

    async fn inspect_status(&self, workload_handle: &str) -> Result<String> {
        let handles = self.handles.lock().await;
        let Some(handle) = handles.get(workload_handle) else {
            return Ok("failed".to_string());
        };

        let alive = tokio::fs::metadata(format!("/proc/{}", handle.jailer_pid))
            .await
            .is_ok();

        Ok(if alive {
            "running".to_string()
        } else {
            "failed".to_string()
        })
    }

    fn logs(&self, workload_handle: &str) -> LogStream {
        let chroot_dir = chroot_dir_for(workload_handle);

        Box::pin(vsock_log_stream(chroot_dir, workload_handle.to_string()))
    }

    async fn exec(&self, workload_handle: &str) -> Result<ExecSession> {
        let chroot_dir = {
            let handles = self.handles.lock().await;
            handles
                .get(workload_handle)
                .context("workload not running here")?
                .chroot_dir
                .clone()
        };

        let stream = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            connect_guest_vsock(&chroot_dir, 10002),
        )
        .await
        .context("Timed out connecting to guest exec vsock port")??;

        let (read_half, write_half) = stream.into_split();

        Ok(ExecSession {
            input: Box::pin(write_half),
            output: Box::pin(read_half),
        })
    }

    async fn stop_workload(&self, workload_handle: &str) -> Result<()> {
        let removed = self.handles.lock().await.remove(workload_handle);
        let Some(handle) = removed else {
            return Ok(());
        };

        if let Err(e) = shutdown_guest(&handle).await {
            warn!(workload_id = %handle.workload_id, error = %e, "Graceful guest shutdown failed, forcing stop");
        }

        let _ = Command::new("systemctl")
            .args(["stop", &jailer_unit_name(&jailer_id_in(&handle.chroot_dir))])
            .status()
            .await;

        if let Err(e) = vm_host::remove_tap(&handle.tap_device).await {
            warn!(workload_id = %handle.workload_id, error = %e, "Failed to delete tap device");
        }

        if let Err(e) = remove_chroot_dir_privileged(&handle.chroot_dir).await {
            warn!(workload_id = %handle.workload_id, error = %e, "Failed to clean up jailer chroot directory");
        }

        if let Some(resource_group_id) = &handle.resource_group_id {
            crate::rg_ipam::release(resource_group_id, &handle.workload_id).await;
        }

        if let Err(e) = crate::nftables::remove_node_port_rules(&handle.workload_id).await {
            warn!(workload_id = %handle.workload_id, error = %e, "Failed to remove node port forwarding rules");
        }

        info!(workload_id = %handle.workload_id, "Firecracker microVM stopped");

        Ok(())
    }

    async fn stats(&self, workload_handle: &str) -> Result<crate::runtime::ContainerStats> {
        let (cgroup_path, previous_cpu_sample, metrics_path, chroot_dir) = {
            let handles = self.handles.lock().await;
            let Some(handle) = handles.get(workload_handle) else {
                return Ok(crate::runtime::ContainerStats::default());
            };
            (
                handle.cgroup_path.clone(),
                Arc::clone(&handle.previous_cpu_sample),
                handle.metrics_path.clone(),
                handle.chroot_dir.clone(),
            )
        };
        let cpu_usage_percent = read_cpu_usage_percent(&cgroup_path, &previous_cpu_sample).await;
        let memory_usage_bytes = read_memory_usage_bytes(&cgroup_path).await;

        let (network_rx_bytes, network_tx_bytes) = read_network_bytes(&metrics_path).await.unzip();
        let volume_usage = read_volume_usage(&chroot_dir, workload_handle).await;

        Ok(crate::runtime::ContainerStats {
            cpu_usage_percent,
            memory_usage_bytes,
            network_rx_bytes,
            network_tx_bytes,
            volume_usage,
        })
    }

    async fn list_managed_workloads(&self) -> Result<Vec<(String, String)>> {
        let mut entries = match tokio::fs::read_dir(JAILER_BASE_DIR).await {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e).context("Failed to read jailer base directory"),
        };

        let mut recovered = Vec::new();

        while let Some(entry) = entries
            .next_entry()
            .await
            .context("Failed to read jailer base directory entry")?
        {
            let chroot_dir = entry.path();
            let Some(jailer_id) = entry.file_name().to_str().map(str::to_string) else {
                continue;
            };

            let Some(sidecar) = vm_host::read_sidecar::<VmSidecarMetadata>(&chroot_dir).await
            else {
                let _ = remove_chroot_dir_privileged(&chroot_dir).await;
                continue;
            };
            let workload_id = sidecar.workload_id.clone();

            let Some(jailer_pid) = find_live_jailer_pid(&jailer_id).await else {
                let _ = remove_chroot_dir_privileged(&chroot_dir).await;
                continue;
            };

            let metrics_path = jailer_vm_root_dir(&chroot_dir, &jailer_id).join("metrics.fifo");
            let handle = VmHandle {
                workload_id: workload_id.clone(),
                jailer_pid,
                cgroup_path: cgroup_path_for(&jailer_id),
                metrics_path,
                chroot_dir,
                tap_device: sidecar.tap_device,
                vsock_cid: sidecar.vsock_cid,
                resource_group_id: sidecar.resource_group_id,
                previous_cpu_sample: Arc::default(),
            };

            self.handles
                .lock()
                .await
                .insert(workload_id.clone(), handle);

            recovered.push((workload_id.clone(), workload_id));
        }

        Ok(recovered)
    }
}

async fn read_network_bytes(metrics_path: &Path) -> Option<(i64, i64)> {
    let content = tokio::time::timeout(
        std::time::Duration::from_millis(500),
        read_metrics_fifo_nonblocking(metrics_path),
    )
    .await
    .ok()??;

    let last_line = content.lines().last()?;
    let sample: serde_json::Value = serde_json::from_str(last_line).ok()?;

    let rx = sample.get("net")?.get("rx_bytes_count")?.as_i64()?;
    let tx = sample.get("net")?.get("tx_bytes_count")?.as_i64()?;

    Some((rx, tx))
}

async fn read_metrics_fifo_nonblocking(metrics_path: &Path) -> Option<String> {
    use std::os::unix::fs::OpenOptionsExt;
    use tokio::io::AsyncReadExt;

    let path = metrics_path.to_owned();
    let std_file = tokio::task::spawn_blocking(move || {
        std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(&path)
    })
    .await
    .ok()?
    .ok()?;

    let mut file = tokio::fs::File::from_std(std_file);
    let mut content = String::new();
    file.read_to_string(&mut content).await.ok()?;
    Some(content)
}

fn jailer_unit_name(jailer_id: &str) -> String {
    format!("csfx-jailer-{}", jailer_id)
}

async fn abort_failed_jailer(jailer_id: &str, tap_device: &str) {
    let _ = Command::new("systemctl")
        .args(["stop", &jailer_unit_name(jailer_id)])
        .status()
        .await;

    if let Err(e) = vm_host::remove_tap(tap_device).await {
        warn!(tap_device = %tap_device, error = %e, "Failed to delete tap device");
    }
}

async fn spawn_jailer(
    jailer_id: &str,
    chroot_dir: &Path,
    api_socket: &str,
    jailer_uid: u32,
    spec: &WorkloadSpec,
) -> Result<u32> {
    let uid_arg = jailer_uid.to_string();
    let gid_arg = process_gid().to_string();
    let cpu_weight_arg = format!("cpu.weight={}", spec.cpu_weight());
    let cpu_max_arg = format!("cpu.max={}", spec.cpu_max());
    let firecracker_bin = firecracker_bin_path();
    let chroot_base_dir = jailer_chroot_base_dir(chroot_dir);
    if chroot_base_dir.exists() {
        remove_chroot_dir_privileged(&chroot_base_dir).await?;
    }
    tokio::fs::create_dir_all(&chroot_base_dir)
        .await
        .context("Failed to create jailer chroot base directory")?;

    let unit_name = jailer_unit_name(jailer_id);
    let status = Command::new("systemd-run")
        .args([
            "--unit",
            &unit_name,
            "--collect",
            "--uid=0",
            "--gid=0",
            "--property=StandardOutput=journal",
            "--property=StandardError=journal",
            "jailer",
            "--id",
            jailer_id,
            "--exec-file",
            &firecracker_bin,
            "--uid",
            &uid_arg,
            "--gid",
            &gid_arg,
            "--chroot-base-dir",
            chroot_base_dir.to_string_lossy().as_ref(),
            "--cgroup-version",
            "2",
            "--parent-cgroup",
            CGROUP_PARENT,
            "--cgroup",
            &cpu_weight_arg,
            "--cgroup",
            &cpu_max_arg,
            "--",
            "--api-sock",
            api_socket,
        ])
        .status()
        .await
        .context("Failed to spawn jailer via systemd-run")?;

    if !status.success() {
        anyhow::bail!("systemd-run failed to start jailer unit {}", unit_name);
    }

    let started = std::time::Instant::now();
    let mut attempt: u32 = 0;
    while started.elapsed() < JAILER_APPEAR_TIMEOUT {
        if let Some(pid) = find_live_jailer_pid(jailer_id).await {
            return Ok(pid);
        }
        let delay =
            crate::backoff::ceiling(JAILER_POLL_MIN_INTERVAL, JAILER_POLL_MAX_INTERVAL, attempt);
        attempt = attempt.saturating_add(1);
        tokio::time::sleep(delay).await;
    }

    anyhow::bail!("jailer process for id {} did not appear", jailer_id)
}

async fn remove_chroot_dir_privileged(path: &Path) -> Result<()> {
    let unit = format!("csfx-jailer-cleanup-{}", vm_host::unit_slug(path));
    let target = path.to_string_lossy();

    vm_host::run_privileged(&unit, "rm", &["-rf", "--", &target])
        .await
        .with_context(|| format!("privileged cleanup of chroot directory {:?} failed", path))
}

fn cgroup_path_for(jailer_id: &str) -> PathBuf {
    service_cgroup_path(&jailer_unit_name(jailer_id))
}

async fn apply_port_dnat(workload_id: &str, guest_ip: &str, spec: &WorkloadSpec) -> Result<()> {
    let Some(ports) = &spec.ports else {
        return Ok(());
    };

    let rg_gateway_ip = spec
        .resource_group_cidr
        .as_deref()
        .and_then(crate::spec::second_host_ip);

    for port in ports {
        let protocol = port.protocol.unwrap_or_default();

        if let Some(node_port) = port.node_port {
            crate::nftables::add_node_port_dnat(
                workload_id,
                protocol,
                node_port,
                guest_ip,
                port.container_port,
            )
            .await
            .context("Failed to add node port dnat rule")?;
        }

        if let Some(rg_port) = port.rg_port {
            let rg_gateway_ip = rg_gateway_ip
                .as_deref()
                .context("rg_port requires a resource group with a cidr")?;
            crate::nftables::add_rg_port_dnat(
                workload_id,
                protocol,
                rg_gateway_ip,
                rg_port,
                guest_ip,
                port.container_port,
            )
            .await
            .context("Failed to add rg port dnat rule")?;
        }
    }

    Ok(())
}

#[derive(serde::Serialize, serde::Deserialize)]
struct VmSidecarMetadata {
    workload_id: String,
    vsock_cid: u32,
    tap_device: String,
    jailer_uid: u32,
    resource_group_id: Option<String>,
    guest_ip: Option<String>,
}

async fn shutdown_guest(handle: &VmHandle) -> Result<()> {
    let jailer_id = jailer_id_in(&handle.chroot_dir);
    let api_socket = jailer_vm_root_dir(&handle.chroot_dir, &jailer_id).join(API_SOCKET_NAME);

    FirecrackerApiClient::new(api_socket.to_string_lossy().to_string())
        .put("/actions", &json!({ "action_type": "SendCtrlAltDel" }))
        .await
        .context("Failed to request guest shutdown")?;

    let deadline = tokio::time::Instant::now() + GRACEFUL_STOP_TIMEOUT;
    while find_live_jailer_pid(&jailer_id).await.is_some() {
        if tokio::time::Instant::now() >= deadline {
            anyhow::bail!(
                "guest did not power off within {} seconds",
                GRACEFUL_STOP_TIMEOUT.as_secs()
            );
        }
        tokio::time::sleep(GRACEFUL_STOP_POLL_INTERVAL).await;
    }

    Ok(())
}

async fn find_live_jailer_pid(jailer_id: &str) -> Option<u32> {
    let mut proc_entries = tokio::fs::read_dir("/proc").await.ok()?;

    while let Ok(Some(entry)) = proc_entries.next_entry().await {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|n| n.parse::<u32>().ok())
        else {
            continue;
        };

        let cmdline_path = entry.path().join("cmdline");
        let Ok(cmdline_raw) = tokio::fs::read(&cmdline_path).await else {
            continue;
        };

        let args: Vec<&str> = cmdline_raw
            .split(|b| *b == 0)
            .filter_map(|part| std::str::from_utf8(part).ok())
            .filter(|part| !part.is_empty())
            .collect();

        let is_jailer_process = args
            .first()
            .map(|a| a.ends_with("jailer") || a.ends_with("firecracker"))
            .unwrap_or(false);
        if !is_jailer_process {
            continue;
        }

        let matches_id = args
            .iter()
            .zip(args.iter().skip(1))
            .any(|(flag, value)| *flag == "--id" && *value == jailer_id);

        if matches_id {
            return Some(pid);
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::boot::{
        create_metrics_fifo, guest_device_letter, reflink_copy, stage_rootfs_into_jail,
    };
    use super::vsock::{query_volume_usage, vsock_uds_path, GUEST_USAGE_MAX_BYTES};
    use super::*;
    use crate::cgroup_stats::read_cgroup_u64;
    use crate::runtime::Runtime;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test]
    async fn sidecar_metadata_round_trips() {
        let dir = std::env::temp_dir().join(format!("csfx-sidecar-test-{}", uuid::Uuid::new_v4()));
        tokio::fs::create_dir_all(&dir).await.unwrap();

        let metadata = VmSidecarMetadata {
            workload_id: "workload-1".to_string(),
            vsock_cid: 1234,
            tap_device: "fctap1234".to_string(),
            jailer_uid: 60001,
            resource_group_id: Some("rg-1".to_string()),
            guest_ip: Some("10.0.0.3".to_string()),
        };

        vm_host::write_sidecar(&dir, &metadata).await.unwrap();
        let read_back = vm_host::read_sidecar::<VmSidecarMetadata>(&dir)
            .await
            .unwrap();

        assert_eq!(read_back.workload_id, metadata.workload_id);
        assert_eq!(read_back.vsock_cid, metadata.vsock_cid);
        assert_eq!(read_back.tap_device, metadata.tap_device);
        assert_eq!(read_back.jailer_uid, metadata.jailer_uid);
        assert_eq!(read_back.resource_group_id, metadata.resource_group_id);
        assert_eq!(read_back.guest_ip, metadata.guest_ip);

        tokio::fs::remove_dir_all(&dir).await.unwrap();
    }

    #[tokio::test]
    async fn missing_sidecar_metadata_returns_none() {
        let dir = std::env::temp_dir().join(format!("csfx-sidecar-test-{}", uuid::Uuid::new_v4()));
        assert!(vm_host::read_sidecar::<VmSidecarMetadata>(&dir)
            .await
            .is_none());
    }

    fn temp_dir() -> PathBuf {
        let id = uuid::Uuid::new_v4().simple().to_string();
        let dir = std::env::temp_dir().join(format!("fc-{}", &id[..8]));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn runtime() -> FirecrackerRuntime {
        crate::client::install_test_crypto_provider();
        let _tools = FakeTools::install(&[("ip", "exit 0")]);
        FirecrackerRuntime::new(
            "key".to_string(),
            Arc::new(crate::local_state::LocalState::open(
                std::env::temp_dir().join(format!("csfx-ls-{}.json", uuid::Uuid::new_v4())),
            )),
            Arc::new(crate::rg_dns::RgDnsRegistry::new()),
            None,
        )
    }

    fn handle(workload_id: &str, cid: u32, dir: &Path) -> VmHandle {
        VmHandle {
            workload_id: workload_id.to_string(),
            jailer_pid: std::process::id(),
            chroot_dir: dir.to_path_buf(),
            tap_device: "fctap1".to_string(),
            vsock_cid: cid,
            resource_group_id: None,
            cgroup_path: dir.join("cgroup"),
            metrics_path: dir.join("metrics.fifo"),
            previous_cpu_sample: Arc::default(),
        }
    }

    #[test]
    fn identifiers_are_derived_from_the_workload_id() {
        let workload_id = "12345678-1234-5678-9abc-def012345678";
        assert_eq!(
            jailer_id_for(workload_id),
            "12345678123456789abcdef012345678"
        );
        assert_eq!(jailer_id_for(workload_id).len(), 32);
        assert_eq!(legacy_jailer_id(workload_id), "12345678");
        assert_eq!(jailer_unit_name("12345678"), "csfx-jailer-12345678");
        assert_eq!(guest_device_letter(0), "/dev/vdb");
        assert_eq!(guest_device_letter(2), "/dev/vdd");
        let path = cgroup_path_for(&jailer_id_for(workload_id));
        assert!(path.ends_with(format!(
            "system.slice/csfx-jailer-{}.service",
            jailer_id_for(workload_id)
        )));
    }

    #[test]
    fn workloads_sharing_a_prefix_get_distinct_jails() {
        let first = "12345678-aaaa-aaaa-aaaa-aaaaaaaaaaaa";
        let second = "12345678-bbbb-bbbb-bbbb-bbbbbbbbbbbb";
        assert_eq!(legacy_jailer_id(first), legacy_jailer_id(second));
        assert_ne!(jailer_id_for(first), jailer_id_for(second));
    }

    #[test]
    fn chroot_dirs_are_found_by_the_full_id_and_by_the_legacy_short_id() {
        let workload_id = "12345678-1234-5678-9abc-def012345678";
        assert!(chroot_dir_for(workload_id).ends_with(jailer_id_for(workload_id)));
        assert_eq!(
            jailer_id_in(Path::new("/var/lib/csfx-agent/firecracker/abc")),
            "abc"
        );
    }

    #[test]
    fn vsock_path_lives_inside_the_jail_root() {
        let chroot = Path::new("/c");
        let path = vsock_uds_path(Path::new("/c/12345678"));
        assert!(path.starts_with("/c/12345678/jail"));
        assert!(path.ends_with("12345678/root/firecracker.socket.vsock"));
        assert_eq!(jailer_chroot_base_dir(chroot), PathBuf::from("/c/jail"));
    }

    #[tokio::test]
    async fn cids_are_unique_per_allocation() {
        let runtime = runtime();
        let first = runtime.allocate_cid().await;
        let second = runtime.allocate_cid().await;
        assert_eq!(second, first + 1);
        let dir = temp_dir();
        runtime
            .handles
            .lock()
            .await
            .insert("w".to_string(), handle("w", second + 1, &dir));
        assert_eq!(runtime.allocate_cid().await, second + 2);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn status_follows_the_tracked_handles() {
        let runtime = runtime();
        let dir = temp_dir();
        assert_eq!(runtime.inspect_status("w").await.unwrap(), "failed");
        runtime
            .handles
            .lock()
            .await
            .insert("w".to_string(), handle("w", 1, &dir));
        assert_eq!(runtime.inspect_status("w").await.unwrap(), "running");
        runtime
            .handles
            .lock()
            .await
            .get_mut("w")
            .unwrap()
            .jailer_pid = u32::MAX;
        assert_eq!(runtime.inspect_status("w").await.unwrap(), "failed");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn stats_read_cgroup_and_metrics_files() {
        let runtime = runtime();
        let dir = temp_dir();
        std::fs::create_dir_all(dir.join("cgroup")).unwrap();
        std::fs::write(dir.join("cgroup/memory.current"), "2048\n").unwrap();
        std::fs::write(dir.join("cgroup/cpu.stat"), "usage_usec 100\nuser_usec 5\n").unwrap();
        std::fs::write(
            dir.join("metrics.fifo"),
            "{\"net\":{\"rx_bytes_count\":1,\"tx_bytes_count\":2}}\n{\"net\":{\"rx_bytes_count\":10,\"tx_bytes_count\":20}}\n",
        )
        .unwrap();
        runtime
            .handles
            .lock()
            .await
            .insert("w".to_string(), handle("w", 1, &dir));

        let first = runtime.stats("w").await.unwrap();
        assert_eq!(first.memory_usage_bytes, Some(2048));
        assert_eq!(first.network_rx_bytes, Some(10));
        assert_eq!(first.network_tx_bytes, Some(20));
        assert!(first.cpu_usage_percent.is_none());

        std::fs::write(dir.join("cgroup/cpu.stat"), "usage_usec 200\n").unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        let second = runtime.stats("w").await.unwrap();
        assert!(second.cpu_usage_percent.unwrap() > 0.0);

        let unknown = runtime.stats("missing").await.unwrap();
        assert!(unknown.memory_usage_bytes.is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn missing_cgroup_files_yield_no_samples() {
        let dir = temp_dir();
        assert!(read_memory_usage_bytes(&dir).await.is_none());
        assert!(read_cgroup_u64(&dir, "cpu.stat", "usage_usec")
            .await
            .is_none());
        assert!(read_network_bytes(&dir.join("none")).await.is_none());
        std::fs::write(dir.join("cpu.stat"), "other 1\n").unwrap();
        assert!(read_cgroup_u64(&dir, "cpu.stat", "usage_usec")
            .await
            .is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn unsupported_lifecycle_calls_are_noops() {
        let runtime = runtime();
        runtime.stop_workload("missing").await.unwrap();
        runtime.check_dns_liveness().await;
        assert!(runtime.exec("missing").await.is_err());
    }

    async fn serve_vsock(chroot: &Path, reply: &'static [u8]) {
        serve_vsock_bytes(chroot, reply.to_vec()).await;
    }

    async fn serve_vsock_bytes(chroot: &Path, reply: Vec<u8>) {
        let path = vsock_uds_path(chroot);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let listener = tokio::net::UnixListener::bind(&path).unwrap();
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = [0u8; 64];
            let read = socket.read(&mut request).await.unwrap();
            assert!(request[..read].starts_with(b"CONNECT "));
            let _ = socket.write_all(&reply).await;
        });
    }

    #[tokio::test]
    async fn oversized_guest_usage_replies_are_rejected_without_buffering_them() {
        let dir = temp_dir();
        let mut reply = b"OK 1\n".to_vec();
        reply.extend(std::iter::repeat_n(
            b'x',
            2 * GUEST_USAGE_MAX_BYTES as usize,
        ));
        serve_vsock_bytes(&dir, reply).await;

        let error = query_volume_usage(&dir).await.unwrap_err().to_string();

        assert!(error.contains("exceeds"), "{error}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn guest_usage_within_the_limit_is_parsed() {
        let dir = temp_dir();
        serve_vsock(&dir, b"OK 1\n[]").await;

        assert!(query_volume_usage(&dir).await.unwrap().is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn vsock_handshake_accepts_ok_and_rejects_refusals() {
        let dir = temp_dir();
        serve_vsock(&dir, b"OK 1\npayload").await;
        let mut stream = connect_guest_vsock(&dir, 10001).await.unwrap();
        let mut rest = Vec::new();
        stream.read_to_end(&mut rest).await.unwrap();
        assert_eq!(rest, b"payload");

        let refusing = temp_dir();
        serve_vsock(&refusing, b"NO\n").await;
        assert!(connect_guest_vsock(&refusing, 10001).await.is_err());
        let unserved = temp_dir();
        assert!(connect_guest_vsock(&unserved, 1).await.is_err());
        for directory in [dir, refusing, unserved] {
            std::fs::remove_dir_all(&directory).unwrap();
        }
    }

    #[tokio::test]
    async fn exec_session_opens_the_exec_vsock_port() {
        let runtime = runtime();
        let dir = temp_dir();
        serve_vsock(&dir, b"OK 2\n").await;
        runtime
            .handles
            .lock()
            .await
            .insert("w".to_string(), handle("w", 1, &dir));
        assert!(runtime.exec("w").await.is_ok());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn log_stream_relays_guest_output_and_reports_failures() {
        use futures_util::StreamExt;
        let dir = temp_dir();
        serve_vsock(&dir, b"OK 1\nhello").await;
        let stream = vsock_log_stream(dir.clone(), "w".to_string());
        futures_util::pin_mut!(stream);
        let chunk = stream.next().await.unwrap().unwrap();
        assert_eq!(&chunk[..], b"hello");
        assert!(stream.next().await.is_none());

        let failing = vsock_log_stream(dir.clone(), "missing".to_string());
        futures_util::pin_mut!(failing);
        assert!(failing.next().await.unwrap().is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    use crate::spec::{PortMapping, PortProtocol};
    use crate::testing::FakeTools;

    fn spec_with_ports(ports: Option<Vec<PortMapping>>, cidr: Option<&str>) -> WorkloadSpec {
        WorkloadSpec {
            workload_id: "w-1".to_string(),
            image: "img".to_string(),
            cpu_millicores: 100,
            cpu_limit_millicores: 100,
            memory_bytes: 1,
            memory_limit_bytes: 1,
            env_vars: None,
            ports,
            volume_mounts: None,
            resource_group_id: None,
            resource_group_cidr: cidr.map(str::to_string),
            guest_ip: None,
            vm_spec: None,
        }
    }

    fn port(
        container: u16,
        protocol: Option<PortProtocol>,
        rg: Option<u16>,
        node: Option<u16>,
    ) -> PortMapping {
        PortMapping {
            container_port: container,
            protocol,
            rg_port: rg,
            node_port: node,
        }
    }

    #[tokio::test]
    async fn workloads_without_ports_add_no_rules() {
        let tools = FakeTools::install(&[("nft", "exit 0")]);

        apply_port_dnat("w-1", "10.0.0.2", &spec_with_ports(None, None))
            .await
            .unwrap();

        assert!(tools.calls("nft").is_empty());
    }

    #[tokio::test]
    async fn node_and_group_ports_become_dnat_rules() {
        let tools = FakeTools::install(&[("nft", "exit 0")]);
        let spec = spec_with_ports(
            Some(vec![
                port(80, None, None, Some(30080)),
                port(53, Some(PortProtocol::Udp), Some(5353), None),
            ]),
            Some("10.20.0.0/24"),
        );

        apply_port_dnat("w-1", "10.20.0.5", &spec).await.unwrap();

        let calls = tools.calls("nft");
        assert_eq!(calls.len(), 2);
        assert!(calls[0].contains("tcp dport 30080 dnat to 10.20.0.5:80"));
        assert!(calls[1].contains("ip daddr 10.20.0.2 udp dport 5353 dnat to 10.20.0.5:53"));
    }

    #[tokio::test]
    async fn nft_never_receives_script_metacharacters() {
        let tools = FakeTools::install(&[("nft", "exit 0")]);
        let spec = spec_with_ports(
            Some(vec![
                port(80, Some(PortProtocol::Tcp), Some(8080), Some(30080)),
                port(53, Some(PortProtocol::Udp), Some(5353), Some(30053)),
            ]),
            Some("10.20.0.0/24"),
        );

        apply_port_dnat("w-1", "10.20.0.5", &spec).await.unwrap();

        let calls = tools.calls("nft");
        assert_eq!(calls.len(), 4);
        for call in calls {
            assert!(!call.contains(['{', '}', ';', '\n']));
        }
    }

    #[tokio::test]
    async fn group_ports_require_a_group_cidr() {
        let tools = FakeTools::install(&[("nft", "exit 0")]);
        let spec = spec_with_ports(Some(vec![port(80, None, Some(8080), None)]), None);

        let error = apply_port_dnat("w-1", "10.0.0.2", &spec)
            .await
            .unwrap_err()
            .to_string();

        assert!(error.contains("rg_port requires a resource group with a cidr"));
        assert!(tools.calls("nft").is_empty());
    }

    #[tokio::test]
    async fn rule_failures_are_attributed_to_the_port_kind() {
        let _tools = FakeTools::install(&[("nft", "echo denied >&2\nexit 1")]);

        let node = spec_with_ports(Some(vec![port(80, None, None, Some(30080))]), None);
        let error = format!(
            "{:#}",
            apply_port_dnat("w", "10.0.0.2", &node).await.unwrap_err()
        );
        assert!(error.contains("Failed to add node port dnat rule"));

        let group = spec_with_ports(
            Some(vec![port(80, None, Some(80), None)]),
            Some("10.0.0.0/24"),
        );
        let error = format!(
            "{:#}",
            apply_port_dnat("w", "10.0.0.2", &group).await.unwrap_err()
        );
        assert!(error.contains("Failed to add rg port dnat rule"));
    }

    #[tokio::test]
    async fn chroot_directories_are_removed_through_a_transient_unit() {
        {
            let tools = FakeTools::install(&[("systemd-run", "exit 0")]);
            remove_chroot_dir_privileged(Path::new("/srv/jail/fc-1/root"))
                .await
                .unwrap();
            let call = &tools.calls("systemd-run")[0];
            assert!(call.contains("--unit=csfx-jailer-cleanup--srv-jail-fc-1-root"));
            assert!(call.ends_with("rm -rf -- /srv/jail/fc-1/root"));
        }
        let _tools = FakeTools::install(&[("systemd-run", "exit 1")]);
        let error = remove_chroot_dir_privileged(Path::new("/srv/jail/x"))
            .await
            .unwrap_err()
            .to_string();
        assert!(error.contains("privileged cleanup of chroot directory"));
    }

    #[tokio::test]
    async fn files_are_staged_with_sparse_reflink_copies() {
        {
            let tools = FakeTools::install(&[("cp", "exit 0")]);
            reflink_copy(Path::new("/a"), Path::new("/b"))
                .await
                .unwrap();
            assert_eq!(
                tools.calls("cp"),
                vec!["--reflink=auto --sparse=always /a /b".to_string()]
            );
        }
        let _tools = FakeTools::install(&[("cp", "exit 1")]);
        assert!(reflink_copy(Path::new("/a"), Path::new("/b"))
            .await
            .is_err());
        assert!(stage_rootfs_into_jail(Path::new("/a"), Path::new("/jail"))
            .await
            .is_err());
    }

    #[test]
    fn metrics_fifos_are_created_idempotently() {
        let path = std::env::temp_dir().join(format!("csfx-fifo-{}", uuid::Uuid::new_v4()));

        create_metrics_fifo(&path).unwrap();
        create_metrics_fifo(&path).unwrap();

        use std::os::unix::fs::FileTypeExt;
        assert!(std::fs::metadata(&path).unwrap().file_type().is_fifo());
        std::fs::remove_file(&path).ok();
    }

    #[tokio::test]
    async fn unknown_jailer_ids_have_no_live_process() {
        assert_eq!(find_live_jailer_pid("csfx-no-such-jailer-id").await, None);
    }

    #[tokio::test]
    async fn sidecar_metadata_is_absent_for_unwritten_directories() {
        let dir = std::env::temp_dir().join(format!("csfx-no-sidecar-{}", uuid::Uuid::new_v4()));
        assert!(vm_host::read_sidecar::<VmSidecarMetadata>(&dir)
            .await
            .is_none());
    }
}
