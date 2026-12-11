use anyhow::{Context, Result};
use nix::mount::{MsFlags, mount};
use nix::sys::reboot::{RebootMode, reboot};
use nix::sys::signal::{Signal, kill};
use nix::sys::wait::{WaitStatus, waitpid};
use nix::unistd::Pid;
use tokio::signal::unix::{Signal as TokioSignal, SignalKind, signal};
use tokio::time::{Duration, timeout};
use tokio_vsock::VsockListener;
use tracing::{error, info, warn};

pub(crate) const SHUTDOWN_GRACE: Duration = Duration::from_secs(20);

pub(crate) fn mount_pseudo_filesystems() {
    let mounts: &[(&str, &str, &str, MsFlags, Option<&str>)] = &[
        (
            "proc",
            "/proc",
            "proc",
            MsFlags::MS_NOSUID | MsFlags::MS_NODEV | MsFlags::MS_NOEXEC,
            None,
        ),
        (
            "sysfs",
            "/sys",
            "sysfs",
            MsFlags::MS_NOSUID | MsFlags::MS_NODEV | MsFlags::MS_NOEXEC,
            None,
        ),
        ("devtmpfs", "/dev", "devtmpfs", MsFlags::MS_NOSUID, None),
        (
            "devpts",
            "/dev/pts",
            "devpts",
            MsFlags::MS_NOSUID | MsFlags::MS_NOEXEC,
            Some("mode=0620,ptmxmode=0666,gid=5"),
        ),
        (
            "cgroup2",
            "/sys/fs/cgroup",
            "cgroup2",
            MsFlags::MS_NOSUID | MsFlags::MS_NODEV | MsFlags::MS_NOEXEC,
            None,
        ),
    ];

    for (source, target, fstype, flags, data) in mounts {
        std::fs::create_dir_all(target).ok();
        if let Err(e) = mount(Some(*source), *target, Some(*fstype), *flags, *data) {
            if e == nix::errno::Errno::EBUSY {
                continue;
            }
            warn!(target = %target, error = %e, "Failed to mount pseudo filesystem");
        }
    }
}

pub(crate) fn wait_for_exit(container_pid: Pid) -> nix::Result<WaitStatus> {
    loop {
        match waitpid(container_pid, None) {
            Ok(status @ WaitStatus::Exited(pid, _)) if pid == container_pid => return Ok(status),
            Ok(status @ WaitStatus::Signaled(pid, _, _)) if pid == container_pid => {
                return Ok(status);
            }
            Ok(_) | Err(nix::errno::Errno::EINTR) => continue,
            Err(e) => return Err(e),
        }
    }
}

pub(crate) struct ShutdownSignals {
    terminate: TokioSignal,
    interrupt: TokioSignal,
    requests: VsockListener,
}

impl ShutdownSignals {
    pub(crate) fn register(requests: VsockListener) -> Result<Self> {
        Ok(Self {
            terminate: signal(SignalKind::terminate())
                .context("Failed to register SIGTERM handler")?,
            interrupt: signal(SignalKind::interrupt())
                .context("Failed to register SIGINT handler")?,
            requests,
        })
    }

    pub(crate) async fn recv(&mut self) {
        tokio::select! {
            _ = self.terminate.recv() => {}
            _ = self.interrupt.recv() => {}
            _ = shutdown_request(&self.requests) => {}
        }
    }
}

pub(crate) async fn shutdown_request(listener: &VsockListener) {
    match listener.accept().await {
        Ok((_, peer)) => info!(peer = ?peer, "shutdown requested over vsock"),
        Err(e) => {
            error!(error = %e, "Failed to accept shutdown request");
            std::future::pending::<()>().await
        }
    }
}

pub(crate) async fn stop_container(
    container_pid: Pid,
    wait_task: &mut tokio::task::JoinHandle<nix::Result<WaitStatus>>,
) -> Result<nix::Result<WaitStatus>, tokio::task::JoinError> {
    info!(
        container_pid = container_pid.as_raw(),
        "shutdown requested, terminating container"
    );
    if let Err(e) = kill(container_pid, Signal::SIGTERM) {
        warn!(error = %e, "Failed to send SIGTERM to container");
    }
    if let Ok(joined) = timeout(SHUTDOWN_GRACE, &mut *wait_task).await {
        return joined;
    }
    warn!(
        grace_seconds = SHUTDOWN_GRACE.as_secs(),
        "container ignored SIGTERM, killing"
    );
    if let Err(e) = kill(container_pid, Signal::SIGKILL) {
        warn!(error = %e, "Failed to send SIGKILL to container");
    }
    wait_task.await
}

pub(crate) fn power_off() -> ! {
    info!("powering off");
    match reboot(RebootMode::RB_POWER_OFF) {
        Ok(_) => unreachable!("reboot syscall does not return on success"),
        Err(e) => {
            error!(error = %e, "power off failed");
            std::process::exit(1);
        }
    }
}
