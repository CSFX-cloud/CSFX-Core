use anyhow::{Context, Result};
use serde_json::json;
use std::path::Path;
use tokio::process::Command;
use tracing::warn;

use super::{
    firecracker_bin_path, jailer_chroot_base_dir, jailer_id_in, jailer_vm_root_dir, VmHandle,
    API_SOCKET_NAME, CGROUP_PARENT, GRACEFUL_STOP_POLL_INTERVAL, GRACEFUL_STOP_TIMEOUT,
    JAILER_APPEAR_TIMEOUT, JAILER_POLL_MAX_INTERVAL, JAILER_POLL_MIN_INTERVAL,
};
use crate::firecracker::api::FirecrackerApiClient;
use crate::spec::WorkloadSpec;
use crate::spec::CPU_PERIOD_MICROS;
use crate::vm_host::{self, process_gid};
use crate::vmm_unit::LaunchManifest;

pub(super) fn jailer_unit_name(jailer_id: &str) -> String {
    format!("csfx-jailer-{}", jailer_id)
}

pub(super) async fn abort_failed_jailer(jailer_id: &str, tap_device: &str) {
    let _ = Command::new("systemctl")
        .args(["stop", &jailer_unit_name(jailer_id)])
        .status()
        .await;

    if let Err(e) = vm_host::remove_tap(tap_device).await {
        warn!(tap_device = %tap_device, error = %e, "Failed to delete tap device");
    }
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

pub(super) async fn remove_chroot_dir_privileged(path: &Path) -> Result<()> {
    let unit = format!("csfx-jailer-cleanup-{}", vm_host::unit_slug(path));
    let target = path.to_string_lossy();

    vm_host::run_privileged(&unit, "rm", &["-rf", "--", &target])
        .await
        .with_context(|| format!("privileged cleanup of chroot directory {:?} failed", path))
}

pub(super) async fn shutdown_guest(handle: &VmHandle) -> Result<()> {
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
