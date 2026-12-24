use crate::guest_guard::GuestSource;
use crate::rg_dhcp::mac_address_for_workload;
use anyhow::{Context, Result};
use serde_json::json;
use std::path::Path;
use tokio::process::Command;
use tracing::{debug, warn};

use super::{
    GuestNetwork, API_SOCKET_NAME, BYTES_PER_MIB, GUEST_KERNEL_PATH, JAIL_KERNEL_NAME,
    JAIL_ROOTFS_NAME, METRICS_FILE_NAME, MIN_MEMORY_MIB, STAGED_BOOT_FILES,
};
use crate::firecracker::api::FirecrackerApiClient;
use crate::spec::WorkloadSpec;
use crate::vm_host;
use crate::vmm_unit;

pub(super) async fn stage_boot_files(
    staging_dir: &Path,
    rootfs_path: &Path,
    jailer_uid: u32,
) -> Result<()> {
    create_metrics_fifo(&staging_dir.join(METRICS_FILE_NAME))
        .context("Failed to create metrics fifo")?;

    debug!(path = ?rootfs_path, staging_dir = ?staging_dir, stage = "stage_kernel", "Staging kernel image for the jail");
    stage_kernel_into_jail(staging_dir)
        .await
        .context("Failed to stage kernel image for the jail")?;

    debug!(path = ?rootfs_path, stage = "stage_rootfs", "Staging rootfs image for the jail");
    stage_rootfs_into_jail(rootfs_path, staging_dir)
        .await
        .context("Failed to stage rootfs image for the jail")?;

    for staged in STAGED_BOOT_FILES {
        vmm_unit::hand_over(&staging_dir.join(staged), jailer_uid)?;
    }
    Ok(())
}

pub(super) async fn boot_vm(
    tap_device: &str,
    vsock_cid: u32,
    api_socket_host_path: &str,
    bridge_iface: Option<&str>,
    spec: &WorkloadSpec,
    guest_network: Option<&GuestNetwork>,
    jailer_uid: u32,
) -> Result<()> {
    let boot_config = VmBootConfig {
        api_socket: api_socket_host_path.to_string(),
        metrics_socket_name: METRICS_FILE_NAME.to_string(),
        tap_device: tap_device.to_string(),
        vsock_cid,
    };
    debug!(
        api_socket = %boot_config.api_socket,
        tap_device = %boot_config.tap_device,
        vsock_cid = boot_config.vsock_cid,
        stage = "boot_config_ready",
        "Boot config assembled, calling Firecracker API"
    );

    configure_and_boot_vm(&boot_config, bridge_iface, spec, guest_network, jailer_uid).await
}

async fn stage_kernel_into_jail(vm_root_dir: &Path) -> Result<()> {
    let source = tokio::fs::canonicalize(GUEST_KERNEL_PATH)
        .await
        .context("Failed to resolve kernel image path")?;
    reflink_copy(&source, &vm_root_dir.join(JAIL_KERNEL_NAME))
        .await
        .context("Failed to copy kernel image into jailer chroot")
}

pub(super) async fn stage_rootfs_into_jail(rootfs_path: &Path, vm_root_dir: &Path) -> Result<()> {
    reflink_copy(rootfs_path, &vm_root_dir.join(JAIL_ROOTFS_NAME))
        .await
        .context("Failed to copy rootfs image into jailer chroot")
}

pub(super) async fn reflink_copy(source: &Path, destination: &Path) -> Result<()> {
    let status = Command::new("cp")
        .args(["--reflink=auto", "--sparse=always"])
        .arg(source)
        .arg(destination)
        .status()
        .await
        .context("Failed to execute cp")?;
    if !status.success() {
        anyhow::bail!("cp failed from {:?} to {:?}", source, destination);
    }
    Ok(())
}

pub(super) fn create_metrics_fifo(path: &Path) -> Result<()> {
    let path_cstr = std::ffi::CString::new(path.as_os_str().as_encoded_bytes())
        .context("Invalid metrics fifo path")?;

    let result = unsafe { libc::mkfifo(path_cstr.as_ptr(), 0o600) };
    if result != 0 {
        let err = std::io::Error::last_os_error();
        if err.kind() != std::io::ErrorKind::AlreadyExists {
            return Err(err).context("mkfifo failed for metrics path");
        }
    }

    Ok(())
}

struct VmBootConfig {
    api_socket: String,
    tap_device: String,
    metrics_socket_name: String,
    vsock_cid: u32,
}

async fn configure_and_boot_vm(
    boot_config: &VmBootConfig,
    bridge_iface: Option<&str>,
    spec: &WorkloadSpec,
    guest_network: Option<&GuestNetwork>,
    jailer_uid: u32,
) -> Result<()> {
    debug!(
        tap_device = %boot_config.tap_device,
        bridge_iface = ?bridge_iface,
        stage = "create_tap_device",
        "Creating tap device"
    );
    let source = GuestSource {
        mac_address: mac_address_for_workload(&spec.workload_id),
        ip: guest_network.map(|network| network.ip.clone()),
    };
    vm_host::create_tap(
        &boot_config.tap_device,
        bridge_iface,
        jailer_uid,
        Some(&source),
    )
    .await?;
    if spec.function.is_some() {
        crate::functions::network::attach_tap(&boot_config.tap_device, boot_config.vsock_cid)
            .await?;
    }

    let client = FirecrackerApiClient::new(boot_config.api_socket.clone());

    let vcpu_count = spec.vcpu_count();
    let mem_size_mib = (spec.memory_limit_bytes / BYTES_PER_MIB).max(MIN_MEMORY_MIB);

    debug!(
        vcpu_count = vcpu_count,
        mem_size_mib = mem_size_mib,
        stage = "machine_config",
        "Configuring machine"
    );
    client
        .put(
            "/machine-config",
            &json!({
                "vcpu_count": vcpu_count,
                "mem_size_mib": mem_size_mib,
            }),
        )
        .await?;

    configure_balloon(&client, spec, mem_size_mib).await?;

    debug!(stage = "metrics_config", "Configuring metrics socket");
    client
        .put(
            "/metrics",
            &json!({
                "metrics_path": boot_config.metrics_socket_name,
            }),
        )
        .await
        .context("Failed to configure metrics")?;

    debug!(stage = "boot_source_config", "Configuring boot source");
    client
        .put(
            "/boot-source",
            &json!({
                "kernel_image_path": JAIL_KERNEL_NAME,
                "boot_args": "console=ttyS0 reboot=k panic=1 pci=off init=/sbin/csfx-guest-init cgroup_no_v1=all systemd.unified_cgroup_hierarchy=1",
            }),
        )
        .await?;

    debug!(stage = "rootfs_drive_config", "Configuring rootfs drive");
    client
        .put(
            "/drives/rootfs",
            &json!({
                "drive_id": "rootfs",
                "path_on_host": JAIL_ROOTFS_NAME,
                "is_root_device": true,
                "is_read_only": false,
            }),
        )
        .await?;

    debug!(
        volume_count = spec.volume_mounts.as_deref().unwrap_or_default().len(),
        stage = "volume_drives_config",
        "Attaching volume drives"
    );
    let mounted_volumes =
        attach_volume_drives(&client, spec.volume_mounts.as_deref().unwrap_or_default()).await?;

    debug!(
        stage = "network_interface_config",
        "Configuring network interface"
    );
    client
        .put(
            "/network-interfaces/eth0",
            &json!({
                "iface_id": "eth0",
                "host_dev_name": boot_config.tap_device,
                "guest_mac": source.mac_address,
            }),
        )
        .await?;

    debug!(
        vsock_cid = boot_config.vsock_cid,
        stage = "vsock_config",
        "Configuring vsock device"
    );
    client
        .put(
            "/vsock",
            &json!({
                "guest_cid": boot_config.vsock_cid,
                "uds_path": format!("{}.vsock", API_SOCKET_NAME),
            }),
        )
        .await?;

    debug!(stage = "mmds_config", "Configuring mmds");
    configure_mmds(&client, &mounted_volumes, guest_network, spec).await?;

    debug!(stage = "instance_start", "Sending InstanceStart action");
    client
        .put("/actions", &json!({ "action_type": "InstanceStart" }))
        .await?;

    debug!(
        stage = "instance_started",
        "InstanceStart accepted by Firecracker"
    );

    Ok(())
}

async fn configure_balloon(
    client: &FirecrackerApiClient,
    spec: &WorkloadSpec,
    mem_size_mib: i64,
) -> Result<()> {
    let balloon_mib = (spec.balloon_bytes() / BYTES_PER_MIB).min(mem_size_mib - MIN_MEMORY_MIB);
    if balloon_mib <= 0 {
        return Ok(());
    }

    debug!(
        balloon_mib = balloon_mib,
        stage = "balloon_config",
        "Configuring memory balloon"
    );
    client
        .put(
            "/balloon",
            &json!({
                "amount_mib": balloon_mib,
                "deflate_on_oom": true,
                "stats_polling_interval_s": 0,
            }),
        )
        .await
        .context("Failed to configure balloon")
}

struct MountedVolume {
    guest_device: String,
    mount_path: String,
}

async fn attach_volume_drives(
    client: &FirecrackerApiClient,
    volume_mounts: &[crate::spec::VolumeMount],
) -> Result<Vec<MountedVolume>> {
    let mut mounted = Vec::with_capacity(volume_mounts.len());

    for (index, volume_mount) in volume_mounts.iter().enumerate() {
        let guest_device = guest_device_letter(index);
        let jail_device_name = jail_device_name(&volume_mount.volume_id);
        let drive_id = volume_mount.volume_id.replace('-', "_");

        if let Err(e) = crate::rbd::grow_filesystem(&volume_mount.device_path).await {
            warn!(volume_id = %volume_mount.volume_id, device = %volume_mount.device_path, error = %e, "Volume filesystem not grown");
        }

        client
            .put(
                &format!("/drives/{}", drive_id),
                &json!({
                    "drive_id": drive_id,
                    "path_on_host": jail_device_name,
                    "is_root_device": false,
                    "is_read_only": false,
                    "cache_type": "Writeback",
                }),
            )
            .await
            .context("Failed to attach volume drive")?;

        mounted.push(MountedVolume {
            guest_device,
            mount_path: volume_mount.mount_path.clone(),
        });
    }

    Ok(mounted)
}

pub(super) fn jail_device_name(volume_id: &str) -> String {
    format!("vd-{volume_id}")
}

pub(super) fn guest_device_letter(index: usize) -> String {
    let letter = (b'b' + index as u8) as char;
    format!("/dev/vd{}", letter)
}

async fn configure_mmds(
    client: &FirecrackerApiClient,
    volumes: &[MountedVolume],
    guest_network: Option<&GuestNetwork>,
    spec: &WorkloadSpec,
) -> Result<()> {
    client
        .put(
            "/mmds/config",
            &json!({
                "version": "V1",
                "network_interfaces": ["eth0"],
            }),
        )
        .await
        .context("Failed to configure mmds")?;

    let volumes_payload: Vec<serde_json::Value> = volumes
        .iter()
        .map(|v| {
            json!({
                "device": v.guest_device,
                "mount_path": v.mount_path,
            })
        })
        .collect();

    let network_payload = guest_network.map(|net| {
        json!({
            "ip": net.ip,
            "prefix": net.prefix,
            "gateway": net.gateway,
            "dns": net.dns,
            "search": net.search,
        })
    });

    client
        .put(
            "/mmds",
            &json!({
                "volumes": volumes_payload,
                "network": network_payload,
                "env": spec.env_vars.clone().unwrap_or_default(),
                "function": spec.function,
            }),
        )
        .await
        .context("Failed to write mmds data")?;

    Ok(())
}
