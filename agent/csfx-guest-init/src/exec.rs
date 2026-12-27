use anyhow::{Context, Result};
use libcontainer::container::builder::ContainerBuilder;
use libcontainer::syscall::syscall::SyscallType;
use nix::pty::openpty;
use nix::sys::wait::waitpid;
use nix::unistd::Pid;
use std::os::fd::OwnedFd;
use tokio::io::unix::AsyncFd;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_vsock::VsockListener;
use tracing::{error, info};

use crate::container::{CONTAINER_ID, CONTAINER_STATE_ROOT};
use crate::pty::{read_pty, register_fd, set_nonblocking, write_pty};

pub(crate) async fn serve_exec(listener: VsockListener) {
    loop {
        let (stream, _) = match listener.accept().await {
            Ok(conn) => conn,
            Err(e) => {
                error!(error = %e, "Failed to accept exec connection");
                continue;
            }
        };

        tokio::spawn(handle_exec_session(stream));
    }
}

pub(crate) async fn handle_exec_session(stream: tokio_vsock::VsockStream) {
    info!("exec session starting");

    let pty = match openpty(None, None) {
        Ok(pty) => pty,
        Err(e) => {
            error!(error = ?e, "Failed to open pty");
            return;
        }
    };

    let slave = pty.slave;
    let child_pid = match exec_shell_in_container(slave).await {
        Ok(pid) => pid,
        Err(e) => {
            error!(error = ?e, "Failed to spawn exec shell");
            return;
        }
    };
    info!(pid = child_pid.as_raw(), "exec shell started in container");

    if let Err(e) = set_nonblocking(&pty.master) {
        error!(error = ?e, "Failed to set pty master nonblocking");
        reap_exec_child(child_pid).await;
        return;
    }

    match register_fd(pty.master) {
        Ok(master) => pipe_pty_to_vsock(master, stream, child_pid).await,
        Err(e) => {
            error!(error = ?e, "Failed to register pty master with async runtime");
            reap_exec_child(child_pid).await;
        }
    }

    info!("exec session ended");
}

pub(crate) async fn exec_shell_in_container(slave: OwnedFd) -> Result<Pid> {
    tokio::task::spawn_blocking(move || -> Result<Pid> {
        let stdin = slave
            .try_clone()
            .context("Failed to clone pty slave for stdin")?;
        let stdout = slave
            .try_clone()
            .context("Failed to clone pty slave for stdout")?;

        let libcontainer_pid =
            ContainerBuilder::new(CONTAINER_ID.to_string(), SyscallType::default())
                .with_root_path(CONTAINER_STATE_ROOT)
                .context("Invalid container state root path")?
                .with_stdin(stdin)
                .with_stdout(stdout)
                .with_stderr(slave)
                .as_tenant()
                .with_container_args(vec!["sh".to_string()])
                .with_detach(true)
                .build()
                .context("Failed to exec into container")?;

        Ok(Pid::from_raw(libcontainer_pid.as_raw()))
    })
    .await
    .context("Exec task panicked")?
}

pub(crate) async fn reap_exec_child(pid: Pid) {
    let _ = nix::sys::signal::kill(pid, nix::sys::signal::Signal::SIGKILL);
    let _ = tokio::task::spawn_blocking(move || waitpid(pid, None)).await;
}

pub(crate) async fn pipe_pty_to_vsock(
    master: AsyncFd<OwnedFd>,
    stream: tokio_vsock::VsockStream,
    child_pid: Pid,
) {
    let (mut vsock_read, mut vsock_write) = stream.into_split();

    let output_task = async {
        let mut buf = [0u8; 4096];
        loop {
            match read_pty(&master, &mut buf).await {
                Ok(0) => break,
                Ok(n) => {
                    if vsock_write.write_all(&buf[..n]).await.is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    };

    let input_task = async {
        let mut buf = [0u8; 4096];
        loop {
            match vsock_read.read(&mut buf).await {
                Ok(0) => break,
                Ok(n) => {
                    if write_pty(&master, &buf[..n]).await.is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    };

    tokio::select! {
        _ = output_task => {}
        _ = input_task => {}
    }

    reap_exec_child(child_pid).await;
}
