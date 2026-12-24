use anyhow::{Context, Result};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio::net::UnixStream;
use tokio::sync::Mutex;
use tracing::{debug, info, warn};

use crate::cgroup_stats::{read_cpu_usage_percent, read_memory_usage_bytes, service_cgroup_path};
use crate::firecracker::rootfs::RootfsBuilder;
use crate::firecracker::site_registry::SiteRegistry;
use crate::rg_dns_process::RgDnsProcessSupervisor;
use crate::runtime::{ExecSession, LogStream};
use crate::spec::{WorkloadSpec, CPU_PERIOD_MICROS};
use crate::vm_host;
use crate::vmm_unit;
use boot::{boot_vm, stage_boot_files};
use jailer::{
    abort_failed_jailer, find_live_jailer_pid, jailer_unit_name, remove_chroot_dir, shutdown_guest,
    spawn_jailer, stop_jailer,
};
use vsock::{connect_guest_vsock, read_volume_usage, vsock_log_stream};

pub(crate) use jailer::jailer_args;

mod boot;
mod jailer;
mod vsock;

pub(crate) const JAILER_BASE_DIR: &str = "/var/lib/csfx-agent/firecracker";
const GUEST_KERNEL_PATH: &str = "/var/lib/csfx-agent/vmlinux";
const TAP_PREFIX: &str = "fctap";
const GUEST_EXEC_PORT: u32 = 10002;
const GUEST_CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);
const GUEST_CID_BASE: u32 = 1000;
const CGROUP_PARENT: &str = "csfx-firecracker";
const BYTES_PER_MIB: i64 = 1024 * 1024;
const MIN_MEMORY_MIB: i64 = 128;
const DEFAULT_FIRECRACKER_BIN_PATH: &str = "/usr/bin/firecracker";
pub(crate) const API_SOCKET_NAME: &str = "firecracker.socket";
const METRICS_FILE_NAME: &str = "metrics.fifo";
const JAIL_KERNEL_NAME: &str = "vmlinux";
const JAIL_ROOTFS_NAME: &str = "rootfs.ext4";
pub(crate) const STAGED_BOOT_FILES: [&str; 3] =
    [JAIL_KERNEL_NAME, JAIL_ROOTFS_NAME, METRICS_FILE_NAME];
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
        .filter_map(|name| {
            name.strip_prefix(TAP_PREFIX)
                .or_else(|| name.strip_prefix(crate::functions::network::TAP_PREFIX))
        })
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

pub(crate) fn jailer_chroot_base_dir(chroot_dir: &Path) -> PathBuf {
    chroot_dir.join("jail")
}

pub(crate) fn jailer_vm_root_dir(chroot_dir: &Path, jailer_id: &str) -> PathBuf {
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

pub(crate) struct GuestNetwork {
    pub(crate) ip: String,
    pub(crate) prefix: String,
    pub(crate) gateway: Option<String>,
    pub(crate) dns: Option<String>,
    pub(crate) search: String,
}

pub struct FirecrackerRuntime {
    wg_private_key_b64: String,
    local_state: Arc<crate::local_state::LocalState>,
    dns_supervisor: RgDnsProcessSupervisor,
    rg_dns_registry: Arc<crate::rg_dns::RgDnsRegistry>,
    handles: Mutex<HashMap<String, VmHandle>>,
    next_cid: Mutex<u32>,
    reconciled: AtomicBool,
    adopted: AtomicBool,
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
            adopted: AtomicBool::new(false),
            site_registry,
        }
    }

    pub async fn reconcile_once(&self) -> Vec<(String, String)> {
        let recovered = vm_host::recover_once(self, &self.reconciled, "microvm").await;
        self.adopted.store(true, Ordering::SeqCst);
        recovered
    }

    pub fn has_adopted_running_vms(&self) -> bool {
        self.adopted.load(Ordering::SeqCst)
    }

    pub async fn connect_guest(&self, workload_handle: &str, port: u32) -> Result<UnixStream> {
        let chroot_dir = {
            let handles = self.handles.lock().await;
            handles
                .get(workload_handle)
                .context("workload not running here")?
                .chroot_dir
                .clone()
        };

        tokio::time::timeout(
            GUEST_CONNECT_TIMEOUT,
            connect_guest_vsock(&chroot_dir, port),
        )
        .await
        .with_context(|| format!("Timed out connecting to guest vsock port {port}"))?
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
        let jailer_uid = vmm_unit::claim_vm_uid(&chroot_dir).await?;

        let vsock_cid = self.allocate_cid().await;
        let tap_device = match spec.function {
            Some(_) => crate::functions::network::tap_name(vsock_cid),
            None => format!("{TAP_PREFIX}{vsock_cid}"),
        };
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
            _ if spec.function.is_some() => {
                Some(crate::functions::network::guest_network(vsock_cid).await)
            }
            _ => None,
        };
        debug!(
            workload_id = %spec.workload_id,
            guest_ip = ?guest_network.as_ref().map(|n| n.ip.clone()),
            stage = "guest_network_ready",
            "Guest network configuration resolved"
        );

        stage_boot_files(&chroot_dir, &rootfs_path, jailer_uid).await?;
        let jailer_pid = spawn_jailer(&jailer_id, &chroot_dir, spec).await?;
        debug!(
            workload_id = %spec.workload_id,
            jailer_pid = jailer_pid,
            jailer_uid = jailer_uid,
            stage = "jailer_spawned",
            "Jailer process spawned"
        );

        let boot_result = boot_vm(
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
        let stream = self.connect_guest(workload_handle, GUEST_EXEC_PORT).await?;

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

        let stopped = stop_jailer(&jailer_id_in(&handle.chroot_dir)).await;

        if let Err(e) = vm_host::remove_tap(&handle.tap_device).await {
            warn!(workload_id = %handle.workload_id, error = %e, "Failed to delete tap device");
        }

        if !stopped {
            warn!(workload_id = %handle.workload_id, "Keeping jailer chroot directory while its unit may still run");
        } else if let Err(e) = remove_chroot_dir(&handle.chroot_dir).await {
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
                let _ = remove_chroot_dir(&chroot_dir).await;
                continue;
            };
            let workload_id = sidecar.workload_id.clone();

            let Some(jailer_pid) = find_live_jailer_pid(&jailer_id).await else {
                let _ = remove_chroot_dir(&chroot_dir).await;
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

#[cfg(test)]
mod tests;
