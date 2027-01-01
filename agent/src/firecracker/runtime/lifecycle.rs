use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tracing::{debug, info, warn};

use super::boot::{boot_vm, stage_boot_files, VmBootConfig};
use super::jailer::{
    abort_failed_jailer, discard_jail, remove_chroot_dir, shutdown_guest, spawn_jailer, stop_jailer,
};
use super::snapshot::{restore_vm, stage_restore_files};
use super::{
    chroot_dir_for, jailer_id_for, jailer_id_in, jailer_vm_root_dir, FirecrackerRuntime,
    GuestNetwork, VmHandle, VmSidecarMetadata, API_SOCKET_NAME, JAILER_BASE_DIR, METRICS_FILE_NAME,
    TAP_PREFIX,
};
use crate::spec::WorkloadSpec;
use crate::vm_host;
use crate::vmm_unit;

impl FirecrackerRuntime {
    pub async fn launch(
        &self,
        spec: &WorkloadSpec,
        rootfs_path: &Path,
        snapshot: Option<&Path>,
    ) -> Result<String> {
        debug!(workload_id = %spec.workload_id, image = %spec.image, path = ?rootfs_path, stage = "launch", "Starting workload deploy");

        let jailer_id = jailer_id_for(&spec.workload_id);
        let chroot_dir = PathBuf::from(JAILER_BASE_DIR).join(&jailer_id);
        if tokio::fs::try_exists(&chroot_dir).await? {
            discard_jail(&chroot_dir)
                .await
                .context("Failed to discard the jail of an earlier start")?;
        }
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
            _ => None,
        };
        debug!(
            workload_id = %spec.workload_id,
            guest_ip = ?guest_network.as_ref().map(|n| n.ip.clone()),
            stage = "guest_network_ready",
            "Guest network configuration resolved"
        );

        match snapshot {
            Some(snapshot) => stage_restore_files(snapshot, &chroot_dir, jailer_uid).await?,
            None => stage_boot_files(&chroot_dir, rootfs_path, jailer_uid).await?,
        }
        let boot_config = VmBootConfig {
            api_socket: api_socket_host_path,
            metrics_socket_name: METRICS_FILE_NAME.to_string(),
            tap_device: tap_device.clone(),
            vsock_cid,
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
        let started = async {
            let jailer_pid = spawn_jailer(&jailer_id, &chroot_dir, spec).await?;
            debug!(
                workload_id = %spec.workload_id,
                jailer_pid = jailer_pid,
                jailer_uid = jailer_uid,
                stage = "jailer_spawned",
                "Jailer process spawned"
            );
            match snapshot {
                Some(_) => restore_vm(&boot_config, spec, jailer_uid).await?,
                None => {
                    boot_vm(
                        &boot_config,
                        bridge_iface.as_deref(),
                        spec,
                        guest_network.as_ref(),
                        jailer_uid,
                    )
                    .await?;
                }
            }
            vm_host::write_sidecar(&chroot_dir, &sidecar)
                .await
                .context("Failed to write vm sidecar metadata")?;
            anyhow::Ok(jailer_pid)
        }
        .await;

        let jailer_pid = match started {
            Ok(jailer_pid) => jailer_pid,
            Err(e) => {
                debug!(workload_id = %spec.workload_id, error = %e, stage = "boot_vm_failed", "Firecracker boot failed, aborting jailer");
                abort_failed_jailer(&jailer_id, &tap_device).await;
                return Err(e);
            }
        };
        debug!(workload_id = %spec.workload_id, stage = "boot_vm_ok", "Firecracker boot succeeded");
        let metrics_path = vm_root_dir.join(METRICS_FILE_NAME);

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

    pub async fn clean_up_failed_launch(&self, workload_id: &str) {
        if let Err(e) = discard_jail(&chroot_dir_for(workload_id)).await {
            warn!(workload_id = %workload_id, error = %e, "Failed to clean up after a failed launch");
        }
    }

    pub async fn remove(&self, workload_handle: &str, graceful: bool) -> Result<()> {
        let removed = self.handles.lock().await.remove(workload_handle);
        let Some(handle) = removed else {
            return Ok(());
        };

        if graceful {
            if let Err(e) = shutdown_guest(&handle).await {
                warn!(workload_id = %handle.workload_id, error = %e, "Graceful guest shutdown failed, forcing stop");
            }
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
}

pub(super) async fn apply_port_dnat(
    workload_id: &str,
    guest_ip: &str,
    spec: &WorkloadSpec,
) -> Result<()> {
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
