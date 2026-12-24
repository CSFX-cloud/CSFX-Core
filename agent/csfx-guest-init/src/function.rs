use anyhow::{Context, Result, ensure};
use nix::sys::time::TimeSpec;
use nix::time::{ClockId, clock_settime};
use serde::Deserialize;
use std::collections::HashMap;
use std::io::{Cursor, Read, Seek};
use std::os::fd::AsRawFd;
use std::path::Path;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio::time::{Duration, Instant, sleep};
use tokio_vsock::{VMADDR_CID_ANY, VsockAddr, VsockListener, VsockStream};
use tracing::{error, info, warn};

use crate::container::{CONTAINER_BUNDLE_PATH, CONTAINER_ROOTFS_DIR, set_process};
use crate::mmds::MmdsNetwork;
use crate::network::{bring_up_interface, configure_network};

const SETUP_PORT: u32 = 10005;
const INVOKE_PORT: u32 = 10006;
const SETUP_GREETING: u8 = 1;
const SETUP_ACCEPTED: u8 = 2;
const MAX_SETUP_BYTES: u64 = 1024 * 1024;
const RANDOM_DEVICE: &str = "/dev/urandom";
const RESEED_RANDOM: u32 = 0x5207;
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

#[derive(Deserialize)]
struct Setup {
    network: MmdsNetwork,
    env: HashMap<String, String>,
    entropy: Vec<u8>,
    unix_time_ms: u64,
}

pub(crate) async fn prepare(function: &MmdsFunction) -> Result<HashMap<String, String>> {
    bring_up_interface("lo").context("Failed to bring up loopback interface")?;
    let rootfs = Path::new(CONTAINER_BUNDLE_PATH).join(CONTAINER_ROOTFS_DIR);
    let bootstrap = function.runtime.bootstrap();
    if let Some(bootstrap) = &bootstrap {
        install_bootstrap(&rootfs, bootstrap)?;
    }
    let listener = VsockListener::bind(VsockAddr::new(VMADDR_CID_ANY, SETUP_PORT))
        .context("Failed to bind vsock setup port")?;
    let target = bootstrap.map(|_| rootfs.join(TASK_DIR));
    let mut setups = collect_setups(listener);
    let env = loop {
        let received = setups
            .recv()
            .await
            .context("The function setup listener stopped")?;
        match apply_setup(received, target.as_deref()).await {
            Ok(env) => break env,
            Err(e) => {
                warn!(error = %format!("{e:#}"), "Function setup failed, waiting for another one")
            }
        }
    };
    tokio::spawn(serve_invocations(function.port));
    Ok(env)
}

struct ReceivedSetup {
    stream: VsockStream,
    setup: Setup,
    archive: Vec<u8>,
}

fn collect_setups(listener: VsockListener) -> mpsc::Receiver<ReceivedSetup> {
    let (sender, receiver) = mpsc::channel(1);
    tokio::spawn(async move {
        loop {
            let accepted = tokio::select! {
                accepted = listener.accept() => accepted,
                () = sender.closed() => return,
            };
            match accepted {
                Ok((stream, _)) => {
                    tokio::spawn(receive_setup(stream, sender.clone()));
                }
                Err(e) => warn!(error = %e, "Failed to accept a function setup connection"),
            }
        }
    });
    receiver
}

async fn receive_setup(mut stream: VsockStream, sender: mpsc::Sender<ReceivedSetup>) {
    let received = async {
        stream
            .write_u8(SETUP_GREETING)
            .await
            .context("Failed to greet the agent")?;
        read_setup(&mut stream).await
    };
    match received.await {
        Ok((setup, archive)) => {
            let received = ReceivedSetup {
                stream,
                setup,
                archive,
            };
            if sender.send(received).await.is_err() {
                info!("Ignoring a function setup after the first one");
            }
        }
        Err(e) => info!(error = %format!("{e:#}"), "Ignoring incomplete function setup"),
    }
}

async fn apply_setup(
    received: ReceivedSetup,
    target: Option<&Path>,
) -> Result<HashMap<String, String>> {
    let ReceivedSetup {
        mut stream,
        setup,
        archive,
    } = received;
    refresh_clock(setup.unix_time_ms)?;
    refresh_randomness(&setup.entropy)?;
    configure_network("eth0", &setup.network).context("Failed to configure guest network")?;
    if let Some(target) = target.map(Path::to_path_buf) {
        tokio::task::spawn_blocking(move || unpack(Cursor::new(archive), &target))
            .await
            .context("Function code unpack task panicked")??;
    }
    stream
        .write_u8(SETUP_ACCEPTED)
        .await
        .context("Failed to confirm the function setup")?;
    Ok(setup.env)
}

async fn read_setup(stream: &mut (impl AsyncRead + Unpin)) -> Result<(Setup, Vec<u8>)> {
    let setup_length = stream
        .read_u32()
        .await
        .context("Failed to read setup size")?;
    let setup = read_block(stream, u64::from(setup_length), MAX_SETUP_BYTES).await?;
    let archive_length = stream
        .read_u64()
        .await
        .context("Failed to read code size")?;
    let archive = read_block(stream, archive_length, MAX_ARCHIVE_BYTES).await?;
    let setup = serde_json::from_slice(&setup).context("Failed to parse the function setup")?;
    Ok((setup, archive))
}

async fn read_block(
    stream: &mut (impl AsyncRead + Unpin),
    length: u64,
    limit: u64,
) -> Result<Vec<u8>> {
    ensure!(
        length <= limit,
        "Function setup is too large bytes={length}"
    );
    let mut block = vec![0; length as usize];
    AsyncReadExt::read_exact(stream, &mut block)
        .await
        .context("Failed to read the function setup")?;
    Ok(block)
}

fn refresh_clock(unix_time_ms: u64) -> Result<()> {
    let now = TimeSpec::from_duration(Duration::from_millis(unix_time_ms));
    clock_settime(ClockId::CLOCK_REALTIME, now).context("Failed to set the guest clock")
}

fn refresh_randomness(entropy: &[u8]) -> Result<()> {
    let mut device = std::fs::OpenOptions::new()
        .write(true)
        .open(RANDOM_DEVICE)
        .context("Failed to open the random device")?;
    std::io::Write::write_all(&mut device, entropy).context("Failed to mix in fresh entropy")?;
    let result = unsafe { libc::ioctl(device.as_raw_fd(), RESEED_RANDOM as _) };
    nix::errno::Errno::result(result).context("Failed to reseed the random generator")?;
    Ok(())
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

    fn target() -> std::path::PathBuf {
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
    async fn setups_are_read_completely_or_rejected() {
        let setup = br#"{"network":{"ip":"100.64.0.2","prefix":"30"},"env":{"A":"b"},"entropy":[1,2],"unix_time_ms":5}"#;
        let mut message = (setup.len() as u32).to_be_bytes().to_vec();
        message.extend_from_slice(setup);
        message.extend_from_slice(&3u64.to_be_bytes());
        message.extend_from_slice(b"zip");
        let (parsed, archive) = read_setup(&mut message.as_slice()).await.unwrap();
        assert_eq!(parsed.env["A"], "b");
        assert_eq!(parsed.entropy, [1, 2]);
        assert_eq!(archive, b"zip");
        assert!(
            read_setup(&mut &message[..message.len() - 1])
                .await
                .is_err()
        );
        assert!(read_setup(&mut &u32::MAX.to_be_bytes()[..]).await.is_err());
        assert!(read_setup(&mut &[][..]).await.is_err());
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
