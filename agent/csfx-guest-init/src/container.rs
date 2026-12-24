use anyhow::{Context, Result};
use libcontainer::container::builder::ContainerBuilder;
use libcontainer::syscall::syscall::SyscallType;
use nix::unistd::Pid;
use std::os::fd::OwnedFd;
use tokio::io::unix::AsyncFd;
use tracing::warn;

use crate::network::write_container_etc_hosts;
use crate::pty::set_nonblocking;

pub(crate) const CONTAINER_ID: &str = "workload";
pub(crate) const CONTAINER_STATE_ROOT: &str = "/run/csfx";
pub(crate) const CONTAINER_ROOTFS_DIR: &str = "rootfs";
pub(crate) const CONTAINER_BUNDLE_PATH: &str = "/csfx-bundle";

pub(crate) fn apply_extra_env(extra_env: &std::collections::HashMap<String, String>) -> Result<()> {
    if extra_env.is_empty() {
        return Ok(());
    }

    edit_process(|process| {
        let mut env = process.env().clone().unwrap_or_default();
        for (key, value) in extra_env {
            env.push(format!("{}={}", key, value));
        }
        process.set_env(Some(env));
    })
}

pub(crate) fn set_process(args: Vec<String>, cwd: &str) -> Result<()> {
    edit_process(|process| {
        process.set_args(Some(args));
        process.set_cwd(cwd.into());
    })
}

fn edit_process(edit: impl FnOnce(&mut oci_spec::runtime::Process)) -> Result<()> {
    let config_path = std::path::Path::new(CONTAINER_BUNDLE_PATH).join("config.json");
    let mut spec = oci_spec::runtime::Spec::load(&config_path)
        .context("Failed to load runtime config.json")?;

    edit(
        spec.process_mut()
            .as_mut()
            .context("Runtime config has no process section")?,
    );

    spec.save(&config_path)
        .context("Failed to save runtime config.json")
}

pub(crate) async fn start_container(
    extra_env: &std::collections::HashMap<String, String>,
) -> Result<(AsyncFd<OwnedFd>, AsyncFd<OwnedFd>, Pid, OwnedFd, OwnedFd)> {
    apply_extra_env(extra_env).context("Failed to apply mmds env to container config")?;
    write_container_etc_hosts();

    let (stdout_read, stdout_write) =
        nix::unistd::pipe().context("Failed to create stdout pipe")?;
    let (stderr_read, stderr_write) =
        nix::unistd::pipe().context("Failed to create stderr pipe")?;

    set_nonblocking(&stdout_read).context("Failed to set stdout pipe non-blocking")?;
    set_nonblocking(&stderr_read).context("Failed to set stderr pipe non-blocking")?;

    let stdout_write_container = stdout_write
        .try_clone()
        .context("Failed to clone stdout pipe for container")?;
    let stderr_write_container = stderr_write
        .try_clone()
        .context("Failed to clone stderr pipe for container")?;

    let container_pid = tokio::task::spawn_blocking(move || -> Result<Pid> {
        let mut container = ContainerBuilder::new(CONTAINER_ID.to_string(), SyscallType::default())
            .with_root_path(CONTAINER_STATE_ROOT)
            .context("Invalid container state root path")?
            .with_stdout(stdout_write_container)
            .with_stderr(stderr_write_container)
            .as_init(CONTAINER_BUNDLE_PATH)
            .with_systemd(false)
            .with_detach(true)
            .build()
            .context("Failed to build container")?;

        container.start().context("Failed to start container")?;

        let libcontainer_pid = container
            .pid()
            .context("Container has no pid after start")?;
        Ok(Pid::from_raw(libcontainer_pid.as_raw()))
    })
    .await
    .context("Container build task panicked")??;

    Ok((
        AsyncFd::new(stdout_read).context("Failed to register stdout pipe")?,
        AsyncFd::new(stderr_read).context("Failed to register stderr pipe")?,
        container_pid,
        stdout_write,
        stderr_write,
    ))
}

pub(crate) fn dump_failure_diagnostics() {
    let config_path = std::path::Path::new(CONTAINER_BUNDLE_PATH).join("config.json");
    match std::fs::read_to_string(&config_path) {
        Ok(contents) => warn!(config = %contents, "debug: container config.json on failure"),
        Err(e) => {
            warn!(error = ?e, path = ?config_path, "debug: failed to read config.json on failure")
        }
    }

    match std::fs::read_to_string("/proc/self/mountinfo") {
        Ok(contents) => warn!(mountinfo = %contents, "debug: guest mountinfo on failure"),
        Err(e) => warn!(error = ?e, "debug: failed to read mountinfo on failure"),
    }

    let rootfs_path = std::path::Path::new(CONTAINER_BUNDLE_PATH).join(CONTAINER_ROOTFS_DIR);
    let conf_d_path = rootfs_path.join("etc/nginx/conf.d");
    match std::fs::metadata(&conf_d_path) {
        Ok(meta) => {
            use std::os::unix::fs::MetadataExt;
            warn!(
                path = ?conf_d_path,
                mode = format!("{:o}", meta.mode()),
                uid = meta.uid(),
                gid = meta.gid(),
                "debug: conf.d metadata on failure"
            );
        }
        Err(e) => warn!(error = ?e, path = ?conf_d_path, "debug: failed to stat conf.d on failure"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_extra_env_needs_no_runtime_config() {
        apply_extra_env(&std::collections::HashMap::new()).unwrap();
        let extra = std::collections::HashMap::from([("A".to_string(), "b".to_string())]);
        assert!(apply_extra_env(&extra).is_err());
    }
}
