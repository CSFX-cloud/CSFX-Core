use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::io::{Cursor, Read, Seek};
use std::path::{Path, PathBuf};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::{Duration, Instant, sleep, timeout};
use tokio_vsock::{VMADDR_CID_ANY, VsockAddr, VsockListener, VsockStream};
use tracing::{error, info, warn};

use crate::container::{CONTAINER_BUNDLE_PATH, CONTAINER_ROOTFS_DIR, set_process};
use crate::network::bring_up_interface;

const CODE_PORT: u32 = 10005;
const INVOKE_PORT: u32 = 10006;
const CODE_TIMEOUT: Duration = Duration::from_secs(60);
const CODE_ACCEPTED: u8 = 1;
const MAX_ARCHIVE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_UNPACKED_BYTES: u64 = 256 * 1024 * 1024;
const TASK_DIR: &str = "var/task";
const RUNTIME_DIR: &str = "var/runtime";
const HANDLER_START_TIMEOUT: Duration = Duration::from_secs(60);
const HANDLER_RECONNECT_TIMEOUT: Duration = Duration::from_secs(1);
const HANDLER_POLL_INTERVAL: Duration = Duration::from_millis(5);
const DEFAULT_FILE_MODE: u32 = 0o644;
const READABLE_BY_ALL: u32 = 0o444;
const PERMISSION_BITS: u32 = 0o755;

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Runtime {
    Nodejs,
    Python,
    Image,
}

#[derive(Debug, Deserialize)]
pub(crate) struct MmdsFunction {
    runtime: Runtime,
    port: u16,
}

struct Bootstrap {
    file_name: &'static str,
    source: &'static str,
    interpreter: &'static str,
}

impl Runtime {
    fn bootstrap(self) -> Option<Bootstrap> {
        match self {
            Runtime::Nodejs => Some(Bootstrap {
                file_name: "bootstrap.mjs",
                source: include_str!("function/bootstrap.mjs"),
                interpreter: "node",
            }),
            Runtime::Python => Some(Bootstrap {
                file_name: "bootstrap.py",
                source: include_str!("function/bootstrap.py"),
                interpreter: "python3",
            }),
            Runtime::Image => None,
        }
    }
}

pub(crate) async fn prepare(function: &MmdsFunction) -> Result<()> {
    bring_up_interface("lo").context("Failed to bring up loopback interface")?;
    if let Some(bootstrap) = function.runtime.bootstrap() {
        let rootfs = Path::new(CONTAINER_BUNDLE_PATH).join(CONTAINER_ROOTFS_DIR);
        timeout(CODE_TIMEOUT, receive_code(rootfs.join(TASK_DIR)))
            .await
            .context("Timed out waiting for the function code")??;
        install_bootstrap(&rootfs, &bootstrap)?;
    }
    tokio::spawn(serve_invocations(function.port));
    Ok(())
}

async fn receive_code(target: PathBuf) -> Result<()> {
    let listener = VsockListener::bind(VsockAddr::new(VMADDR_CID_ANY, CODE_PORT))
        .context("Failed to bind vsock code port")?;
    let (mut stream, _) = listener
        .accept()
        .await
        .context("Failed to accept the function code connection")?;
    let length = stream
        .read_u64()
        .await
        .context("Failed to read code size")?;
    ensure!(
        length <= MAX_ARCHIVE_BYTES,
        "Function code is too large bytes={length}"
    );
    let mut archive = vec![0; length as usize];
    AsyncReadExt::read_exact(&mut stream, &mut archive)
        .await
        .context("Failed to read the function code")?;
    tokio::task::spawn_blocking(move || unpack(Cursor::new(archive), &target))
        .await
        .context("Function code unpack task panicked")??;
    stream
        .write_u8(CODE_ACCEPTED)
        .await
        .context("Failed to confirm the function code")
}

fn unpack(archive: impl Read + Seek, target: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;

    let mut archive = zip::ZipArchive::new(archive).context("Function code is not a zip file")?;
    let mut remaining = MAX_UNPACKED_BYTES;
    std::fs::create_dir_all(target).context("Failed to create the task directory")?;
    for index in 0..archive.len() {
        let entry = archive
            .by_index(index)
            .context("Failed to read zip entry")?;
        let relative = entry
            .enclosed_name()
            .with_context(|| format!("Unsafe path in function code entry={index}"))?;
        ensure!(
            !entry.is_symlink(),
            "Function code contains a symlink path={relative:?}"
        );
        let path = target.join(relative);
        if entry.is_dir() {
            std::fs::create_dir_all(&path).context("Failed to create code directory")?;
            continue;
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).context("Failed to create code directory")?;
        }
        let mode = entry.unix_mode().unwrap_or(DEFAULT_FILE_MODE) & PERMISSION_BITS;
        let mut file = std::fs::File::create(&path).context("Failed to create code file")?;
        let written = std::io::copy(&mut entry.take(remaining + 1), &mut file)
            .context("Failed to unpack code file")?;
        ensure!(written <= remaining, "Unpacked function code is too large");
        remaining -= written;
        file.set_permissions(std::fs::Permissions::from_mode(mode | READABLE_BY_ALL))
            .context("Failed to set code file permissions")?;
    }
    Ok(())
}

fn install_bootstrap(rootfs: &Path, bootstrap: &Bootstrap) -> Result<()> {
    let directory = rootfs.join(RUNTIME_DIR);
    std::fs::create_dir_all(&directory).context("Failed to create the runtime directory")?;
    std::fs::write(directory.join(bootstrap.file_name), bootstrap.source)
        .context("Failed to write the runtime bootstrap")?;
    set_process(
        vec![
            bootstrap.interpreter.to_string(),
            format!("/{RUNTIME_DIR}/{}", bootstrap.file_name),
        ],
        &format!("/{TASK_DIR}"),
    )
}

async fn serve_invocations(port: u16) {
    if let Err(e) = connect_handler(port, HANDLER_START_TIMEOUT).await {
        warn!(port, error = %e, "Function handler did not start listening");
        return;
    }
    let listener = match VsockListener::bind(VsockAddr::new(VMADDR_CID_ANY, INVOKE_PORT)) {
        Ok(listener) => listener,
        Err(e) => {
            error!(error = %e, "Failed to bind vsock invoke port");
            return;
        }
    };
    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                tokio::spawn(forward_invocation(stream, port));
            }
            Err(e) => {
                warn!(error = %e, "Failed to accept invocation");
                sleep(HANDLER_POLL_INTERVAL).await;
            }
        }
    }
}

async fn forward_invocation(mut stream: VsockStream, port: u16) {
    let mut handler = match connect_handler(port, HANDLER_RECONNECT_TIMEOUT).await {
        Ok(handler) => handler,
        Err(e) => {
            warn!(port, error = %e, "Function handler is not reachable");
            return;
        }
    };
    if let Err(e) = tokio::io::copy_bidirectional(&mut stream, &mut handler).await {
        info!(error = %e, "Invocation connection closed");
    }
}

async fn connect_handler(port: u16, limit: Duration) -> std::io::Result<TcpStream> {
    let deadline = Instant::now() + limit;
    loop {
        match TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)).await {
            Ok(stream) => {
                stream.set_nodelay(true)?;
                return Ok(stream);
            }
            Err(e) if Instant::now() >= deadline => return Err(e),
            Err(_) => sleep(HANDLER_POLL_INTERVAL).await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    fn target() -> PathBuf {
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(0);
        std::env::temp_dir().join(format!(
            "csfx-function-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ))
    }

    fn archive(files: &[(&str, &str)]) -> Cursor<Vec<u8>> {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, content) in files {
            writer
                .start_file(*name, SimpleFileOptions::default())
                .unwrap();
            writer.write_all(content.as_bytes()).unwrap();
        }
        writer.finish().unwrap()
    }

    #[test]
    fn code_is_unpacked_with_its_directories() {
        let target = target();
        unpack(
            archive(&[("index.mjs", "a"), ("lib/deep/x.js", "b")]),
            &target,
        )
        .unwrap();
        assert_eq!(std::fs::read(target.join("index.mjs")).unwrap(), b"a");
        assert_eq!(std::fs::read(target.join("lib/deep/x.js")).unwrap(), b"b");
        std::fs::remove_dir_all(target).unwrap();
    }

    #[test]
    fn unsafe_archives_are_rejected() {
        let target = target();
        assert!(unpack(archive(&[("../escape", "x")]), &target).is_err());
        assert!(!target.parent().unwrap().join("escape").exists());
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        writer
            .add_symlink("link", "/etc", SimpleFileOptions::default())
            .unwrap();
        assert!(unpack(writer.finish().unwrap(), &target).is_err());
        assert!(unpack(Cursor::new(b"no zip".to_vec()), &target).is_err());
        std::fs::remove_dir_all(target).unwrap();
    }

    #[test]
    fn functions_are_described_by_runtime_and_port() {
        let function: MmdsFunction =
            serde_json::from_str(r#"{"runtime":"nodejs","port":8080}"#).unwrap();
        assert_eq!(function.runtime, Runtime::Nodejs);
        assert_eq!(function.port, 8080);
        assert!(Runtime::Image.bootstrap().is_none());
        assert_eq!(Runtime::Python.bootstrap().unwrap().interpreter, "python3");
    }

    #[tokio::test]
    async fn the_handler_is_awaited_until_it_listens() {
        let reserved = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = reserved.local_addr().unwrap().port();
        drop(reserved);
        assert!(connect_handler(port, Duration::ZERO).await.is_err());
        let waiting = tokio::spawn(connect_handler(port, Duration::from_secs(5)));
        sleep(Duration::from_millis(30)).await;
        let _listener = tokio::net::TcpListener::bind(("127.0.0.1", port))
            .await
            .unwrap();
        assert!(waiting.await.unwrap().is_ok());
    }
}
