use anyhow::{Context, Result};
use serde_json::json;
use std::path::Path;
use tracing::{debug, warn};

use super::boot::jail_device_name;
use super::vsock::request_guest_shutdown;
use super::{
    firecracker_bin_path, jailer_chroot_base_dir, jailer_id_in, jailer_vm_root_dir, VmHandle,
    API_SOCKET_NAME, CGROUP_PARENT, CPU_PERIOD_MICROS, GRACEFUL_STOP_POLL_INTERVAL,
    GRACEFUL_STOP_TIMEOUT, JAILER_APPEAR_TIMEOUT, JAILER_POLL_MAX_INTERVAL,
    JAILER_POLL_MIN_INTERVAL,
};
use crate::firecracker::api::FirecrackerApiClient;
use crate::spec::WorkloadSpec;
use crate::vm_host;
use crate::vmm_unit::{self, LaunchManifest, StagedVolume, VmmKind};

fn legacy_jailer_unit_name(jailer_id: &str) -> String {
    format!("csfx-jailer-{jailer_id}")
}

pub(super) async fn stop_jailer(jailer_id: &str) -> bool {
    let stopped = vmm_unit::stop(
        VmmKind::Firecracker,
        jailer_id,
        &legacy_jailer_unit_name(jailer_id),
    )
    .await;
    if let Err(e) = &stopped {
        warn!(jailer_id = %jailer_id, error = %e, "Failed to stop jailer unit");
    }
    stopped.is_ok()
}

pub(super) async fn abort_failed_jailer(jailer_id: &str, tap_device: &str) {
    stop_jailer(jailer_id).await;

    if let Err(e) = vm_host::remove_tap(tap_device).await {
        warn!(tap_device = %tap_device, error = %e, "Failed to delete tap device");
    }
}

pub(super) async fn discard_jail(chroot_dir: &Path) -> Result<()> {
    let jailer_id = jailer_id_in(chroot_dir);
    anyhow::ensure!(
        stop_jailer(&jailer_id).await,
        "jailer unit {jailer_id} may still run"
    );
    remove_chroot_dir(chroot_dir).await
}

pub(crate) fn jailer_args(
    jailer_id: &str,
    chroot_dir: &Path,
    uid: u32,
    manifest: &LaunchManifest,
) -> Vec<String> {
    let uid = uid.to_string();
    [
        "--id",
        jailer_id,
        "--exec-file",
        &firecracker_bin_path(),
        "--uid",
        &uid,
        "--gid",
        &uid,
        "--chroot-base-dir",
        &jailer_chroot_base_dir(chroot_dir).to_string_lossy(),
        "--cgroup-version",
        "2",
        "--parent-cgroup",
        CGROUP_PARENT,
        "--cgroup",
        &format!("cpu.weight={}", manifest.cpu_weight),
        "--cgroup",
        &format!("cpu.max={} {CPU_PERIOD_MICROS}", manifest.cpu_quota_micros),
        "--",
        "--api-sock",
        API_SOCKET_NAME,
    ]
    .map(str::to_string)
    .to_vec()
}

pub(super) async fn spawn_jailer(
    jailer_id: &str,
    chroot_dir: &Path,
    spec: &WorkloadSpec,
) -> Result<u32> {
    let manifest = LaunchManifest {
        volumes: spec
            .volume_mounts
            .as_deref()
            .unwrap_or_default()
            .iter()
            .map(|mount| StagedVolume {
                device_path: mount.device_path.clone(),
                name: jail_device_name(&mount.volume_id),
            })
            .collect(),
        cpu_weight: spec.cpu_weight().unsigned_abs(),
        cpu_quota_micros: spec.cpu_quota_micros().unsigned_abs(),
        ..LaunchManifest::default()
    };
    vmm_unit::write_launch_manifest(chroot_dir, &manifest).await?;
    vmm_unit::start(VmmKind::Firecracker, jailer_id, &[]).await?;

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

pub(super) async fn remove_chroot_dir(path: &Path) -> Result<()> {
    match tokio::fs::remove_dir_all(path).await {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(e).with_context(|| format!("Failed to remove chroot directory {path:?}"))
        }
        _ => Ok(()),
    }
}

pub(super) async fn shutdown_guest(handle: &VmHandle) -> Result<()> {
    let jailer_id = jailer_id_in(&handle.chroot_dir);
    let api_socket = jailer_vm_root_dir(&handle.chroot_dir, &jailer_id).join(API_SOCKET_NAME);

    let ctrl_alt_del = FirecrackerApiClient::new(api_socket.to_string_lossy().to_string())
        .put("/actions", &json!({ "action_type": "SendCtrlAltDel" }))
        .await;
    if let Err(e) = ctrl_alt_del {
        debug!(jailer_id = %jailer_id, error = %e, "Ctrl-Alt-Del unavailable, requesting shutdown over vsock");
        request_guest_shutdown(&handle.chroot_dir)
            .await
            .context("Failed to request guest shutdown")?;
    }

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

pub(super) async fn find_live_jailer_pid(jailer_id: &str) -> Option<u32> {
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
