use std::os::fd::OwnedFd;
use tokio::io::AsyncWriteExt;
use tokio::io::unix::AsyncFd;
use tokio_vsock::VsockListener;
use tracing::{error, info};

use crate::pty::read_pty;

pub(crate) const LOG_BACKLOG_CAPACITY: usize = 65536;

pub(crate) fn push_to_backlog(backlog: &mut std::collections::VecDeque<u8>, chunk: &[u8]) {
    if chunk.len() >= LOG_BACKLOG_CAPACITY {
        backlog.clear();
        backlog.extend(&chunk[chunk.len() - LOG_BACKLOG_CAPACITY..]);
        return;
    }

    let overflow = (backlog.len() + chunk.len()).saturating_sub(LOG_BACKLOG_CAPACITY);
    backlog.drain(..overflow);
    backlog.extend(chunk);
}

pub(crate) async fn accept_log_client(
    listener: &VsockListener,
    backlog: &std::collections::VecDeque<u8>,
) -> Option<tokio_vsock::VsockStream> {
    let (mut conn, addr) = match listener.accept().await {
        Ok(accepted) => accepted,
        Err(e) => {
            error!(error = %e, "Failed to accept log connection");
            return None;
        }
    };
    info!(target: "workload.logstream", peer = ?addr, "log client accepted");

    let (front, back) = backlog.as_slices();
    if let Err(e) = conn.write_all(front).await.and(conn.write_all(back).await) {
        info!(target: "workload.logstream", error = %e, "failed replaying log backlog to new client");
        return None;
    }

    Some(conn)
}

pub(crate) async fn stream_logs(
    listener: VsockListener,
    stdout: AsyncFd<OwnedFd>,
    stderr: AsyncFd<OwnedFd>,
) {
    let mut client: Option<tokio_vsock::VsockStream> = None;
    let mut backlog: std::collections::VecDeque<u8> =
        std::collections::VecDeque::with_capacity(LOG_BACKLOG_CAPACITY);

    let mut stdout_buf = [0u8; 4096];
    let mut stderr_buf = [0u8; 4096];
    let mut stdout_open = true;
    let mut stderr_open = true;

    while stdout_open || stderr_open {
        tokio::select! {
            accepted = accept_log_client(&listener, &backlog) => {
                if accepted.is_some() {
                    client = accepted;
                }
            }
            result = read_pty(&stdout, &mut stdout_buf), if stdout_open => {
                match result {
                    Ok(0) => stdout_open = false,
                    Ok(n) => {
                        info!(target: "workload.stdout", "{}", String::from_utf8_lossy(&stdout_buf[..n]).trim_end());
                        push_to_backlog(&mut backlog, &stdout_buf[..n]);
                        if let Some(stream) = client.as_mut() {
                            info!(target: "workload.logstream", bytes = n, "writing stdout chunk to log client");
                            match stream.write_all(&stdout_buf[..n]).await {
                                Ok(()) => info!(target: "workload.logstream", "stdout chunk written to log client"),
                                Err(e) => {
                                    info!(target: "workload.logstream", error = %e, "failed writing stdout chunk to log client");
                                    client = None;
                                }
                            }
                        } else {
                            info!(target: "workload.logstream", "no log client connected, dropping stdout chunk");
                        }
                    }
                    Err(_) => stdout_open = false,
                }
            }
            result = read_pty(&stderr, &mut stderr_buf), if stderr_open => {
                match result {
                    Ok(0) => stderr_open = false,
                    Ok(n) => {
                        info!(target: "workload.stderr", "{}", String::from_utf8_lossy(&stderr_buf[..n]).trim_end());
                        push_to_backlog(&mut backlog, &stderr_buf[..n]);
                        if let Some(stream) = client.as_mut() {
                            info!(target: "workload.logstream", bytes = n, "writing stderr chunk to log client");
                            match stream.write_all(&stderr_buf[..n]).await {
                                Ok(()) => info!(target: "workload.logstream", "stderr chunk written to log client"),
                                Err(e) => {
                                    info!(target: "workload.logstream", error = %e, "failed writing stderr chunk to log client");
                                    client = None;
                                }
                            }
                        } else {
                            info!(target: "workload.logstream", "no log client connected, dropping stderr chunk");
                        }
                    }
                    Err(_) => stderr_open = false,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backlog_keeps_only_the_newest_bytes() {
        let mut backlog = std::collections::VecDeque::new();
        push_to_backlog(&mut backlog, b"abc");
        push_to_backlog(&mut backlog, b"def");
        assert_eq!(backlog.iter().copied().collect::<Vec<_>>(), b"abcdef");

        let full = vec![1u8; LOG_BACKLOG_CAPACITY - 2];
        push_to_backlog(&mut backlog, &full);
        assert_eq!(backlog.len(), LOG_BACKLOG_CAPACITY);
        assert_eq!(backlog.back(), Some(&1));
        assert_eq!(backlog.front(), Some(&b'e'));

        let oversized = vec![7u8; LOG_BACKLOG_CAPACITY + 10];
        push_to_backlog(&mut backlog, &oversized);
        assert_eq!(backlog.len(), LOG_BACKLOG_CAPACITY);
        assert!(backlog.iter().all(|b| *b == 7));
    }
}
