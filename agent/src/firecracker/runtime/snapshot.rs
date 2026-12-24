use anyhow::{Context, Result};
use serde_json::json;
use std::path::Path;
use std::time::Duration;

use super::boot::{
    configure_metrics, create_metrics_fifo, prepare_tap, reflink_copy, stage_rootfs_into_jail,
    VmBootConfig,
};
use super::{
    jailer_id_in, jailer_vm_root_dir, API_SOCKET_NAME, JAIL_ROOTFS_NAME, METRICS_FILE_NAME,
    STAGED_RESTORE_FILES,
};
use crate::firecracker::api::FirecrackerApiClient;
use crate::spec::WorkloadSpec;
use crate::vmm_unit;

pub(crate) const STATE_FILE_NAME: &str = "vm.state";
pub(crate) const MEMORY_FILE_NAME: &str = "vm.memory";
const SNAPSHOT_TIMEOUT: Duration = Duration::from_secs(60);

pub(super) async fn capture(chroot_dir: &Path, target: &Path) -> Result<()> {
    let root = jailer_vm_root_dir(chroot_dir, &jailer_id_in(chroot_dir));
    let client =
        FirecrackerApiClient::new(root.join(API_SOCKET_NAME).to_string_lossy().to_string());
    client
        .send(
            "PATCH",
            "/vm",
            &json!({ "state": "Paused" }),
            SNAPSHOT_TIMEOUT,
        )
        .await
        .context("Failed to pause the microvm")?;
    client
        .send(
            "PUT",
            "/snapshot/create",
            &json!({
                "snapshot_type": "Full",
                "snapshot_path": STATE_FILE_NAME,
                "mem_file_path": MEMORY_FILE_NAME,
            }),
            SNAPSHOT_TIMEOUT,
        )
        .await
        .context("Failed to create the snapshot")?;
    for name in [STATE_FILE_NAME, MEMORY_FILE_NAME, JAIL_ROOTFS_NAME] {
        reflink_copy(&root.join(name), &target.join(name))
            .await
            .with_context(|| format!("Failed to keep snapshot file {name}"))?;
    }
    Ok(())
}

pub(super) async fn stage_restore_files(
    snapshot: &Path,
    staging_dir: &Path,
    jailer_uid: u32,
) -> Result<()> {
    create_metrics_fifo(&staging_dir.join(METRICS_FILE_NAME))?;
    stage_rootfs_into_jail(&snapshot.join(JAIL_ROOTFS_NAME), staging_dir).await?;
    for name in [STATE_FILE_NAME, MEMORY_FILE_NAME] {
        reflink_copy(&snapshot.join(name), &staging_dir.join(name))
            .await
            .with_context(|| format!("Failed to stage snapshot file {name}"))?;
    }
    for staged in STAGED_RESTORE_FILES {
        vmm_unit::hand_over(&staging_dir.join(staged), jailer_uid)?;
    }
    Ok(())
}

pub(super) async fn restore_vm(
    boot_config: &VmBootConfig,
    spec: &WorkloadSpec,
    jailer_uid: u32,
) -> Result<()> {
    prepare_tap(boot_config, None, spec, None, jailer_uid).await?;
    let client = FirecrackerApiClient::new(boot_config.api_socket.clone());
    configure_metrics(&client, boot_config).await?;
    client
        .put(
            "/snapshot/load",
            &json!({
                "snapshot_path": STATE_FILE_NAME,
                "mem_backend": { "backend_type": "File", "backend_path": MEMORY_FILE_NAME },
                "network_overrides": [
                    { "iface_id": "eth0", "host_dev_name": boot_config.tap_device }
                ],
                "resume_vm": true,
            }),
        )
        .await
        .context("Failed to load the snapshot")
}
