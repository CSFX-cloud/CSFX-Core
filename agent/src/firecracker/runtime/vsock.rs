use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;
use tracing::{debug, info, warn};

use super::{jailer_id_in, jailer_vm_root_dir, API_SOCKET_NAME};
use crate::runtime::VolumeUsage;

pub(super) fn vsock_uds_path(chroot_dir: &Path) -> PathBuf {
    let jailer_id = jailer_id_in(chroot_dir);
    jailer_vm_root_dir(chroot_dir, &jailer_id).join(format!("{}.vsock", API_SOCKET_NAME))
}

pub(super) async fn connect_guest_vsock(chroot_dir: &Path, port: u32) -> Result<UnixStream> {
    let uds_path = vsock_uds_path(chroot_dir);

    let mut stream = crate::firecracker::uds::connect(&uds_path)
        .await
        .with_context(|| format!("Failed to connect to vsock uds {}", uds_path.display()))?;

    stream
        .write_all(format!("CONNECT {}\n", port).as_bytes())
        .await
        .context("Failed to write vsock CONNECT handshake")?;

    let mut response = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        stream
            .read_exact(&mut byte)
            .await
            .context("Failed to read vsock CONNECT response")?;
        if byte[0] == b'\n' {
            break;
        }
        response.push(byte[0]);
    }

    let response = String::from_utf8_lossy(&response);
    if !response.starts_with("OK ") {
        anyhow::bail!("vsock CONNECT to port {} refused: {}", port, response);
    }

    Ok(stream)
}

const GUEST_SHUTDOWN_PORT: u32 = 10004;
const GUEST_SHUTDOWN_CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

pub(super) async fn request_guest_shutdown(chroot_dir: &Path) -> Result<()> {
    tokio::time::timeout(
        GUEST_SHUTDOWN_CONNECT_TIMEOUT,
        connect_guest_vsock(chroot_dir, GUEST_SHUTDOWN_PORT),
    )
    .await
    .context("Timed out requesting guest shutdown over vsock")??;
    Ok(())
}

const GUEST_USAGE_PORT: u32 = 10003;
const GUEST_USAGE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(2);

pub(super) const GUEST_USAGE_MAX_BYTES: u64 = 64 * 1024;

pub(super) async fn query_volume_usage(chroot_dir: &Path) -> Result<Vec<VolumeUsage>> {
    let stream = connect_guest_vsock(chroot_dir, GUEST_USAGE_PORT).await?;
    let mut payload = Vec::new();
    let mut limited = stream.take(GUEST_USAGE_MAX_BYTES + 1);
    limited
        .read_to_end(&mut payload)
        .await
        .context("Failed to read guest volume usage")?;
    if payload.len() as u64 > GUEST_USAGE_MAX_BYTES {
        anyhow::bail!("Guest volume usage exceeds {} bytes", GUEST_USAGE_MAX_BYTES);
    }
    serde_json::from_slice(&payload).context("Failed to parse guest volume usage")
}

pub(super) async fn read_volume_usage(chroot_dir: &Path, workload_id: &str) -> Vec<VolumeUsage> {
    let query = query_volume_usage(chroot_dir);
    match tokio::time::timeout(GUEST_USAGE_TIMEOUT, query).await {
        Ok(Ok(usage)) => usage,
        Ok(Err(e)) => {
            debug!(workload_id = %workload_id, error = %e, "Guest volume usage unavailable");
            Vec::new()
        }
        Err(_) => {
            debug!(workload_id = %workload_id, "Guest volume usage timed out");
            Vec::new()
        }
    }
}

pub(super) fn vsock_log_stream(
    chroot_dir: PathBuf,
    workload_id: String,
) -> impl futures_util::Stream<Item = Result<axum::body::Bytes, std::io::Error>> {
    async_stream::stream! {
        info!(workload_id = %workload_id, "connecting to guest log vsock");
        let connect_result = connect_guest_vsock(&chroot_dir, 10001).await;

        let mut stream = match connect_result {
            Ok(s) => s,
            Err(e) => {
                warn!(workload_id = %workload_id, error = ?e, "failed to connect to guest log vsock");
                yield Err(std::io::Error::other(e));
                return;
            }
        };
        info!(workload_id = %workload_id, "guest log vsock connected");

        let mut buf = [0u8; 4096];
        let mut total_bytes: u64 = 0;
        loop {
            match stream.read(&mut buf).await {
                Ok(0) => {
                    info!(workload_id = %workload_id, total_bytes, "guest log vsock closed by peer");
                    break;
                }
                Ok(n) => {
                    total_bytes += n as u64;
                    yield Ok(axum::body::Bytes::copy_from_slice(&buf[..n]));
                }
                Err(e) => {
                    warn!(workload_id = %workload_id, total_bytes, error = ?e, "guest log vsock read failed");
                    yield Err(e);
                    break;
                }
            }
        }
    }
}
