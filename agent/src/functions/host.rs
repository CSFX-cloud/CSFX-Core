use anyhow::{ensure, Context, Result};
use axum::body::{to_bytes, Body};
use axum::http::{header, HeaderValue, Request};
use base64::{engine::general_purpose::STANDARD, Engine};
use csfx_agent_api::functions::{FunctionSpec, MAX_PAYLOAD_BYTES};
use futures_util::StreamExt;
use hyper_util::rt::TokioIo;
use ring::rand::{SecureRandom, SystemRandom};
use serde_json::json;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;
use tokio::time::{timeout, Instant};
use tracing::{debug, info, warn};

use super::network;
use super::payload::{client_facing, guest_facing, Invocation, Reply};
use super::pool::{InstanceHost, StartFailure};
use super::templates::{Build, Templates};
use crate::firecracker::runtime::{FirecrackerRuntime, GuestNetwork};
use crate::runtime::Runtime;
use crate::spec::{FunctionBoot, WorkloadSpec};

const SETUP_PORT: u32 = 10005;
const RESTORE_TIMEOUT: Duration = Duration::from_secs(5);
const GREETING_TIMEOUT: Duration = Duration::from_millis(500);
const SETUP_TIMEOUT: Duration = Duration::from_secs(20);
const ENTROPY_BYTES: usize = 32;
const TEMPLATE_MEMORY_HEADROOM: u64 = 3;
const INVOKE_PORT: u32 = 10006;
const HANDLER_PORT: u16 = 8080;
const GUEST_BOOT_TIMEOUT: Duration = Duration::from_secs(60);
const GUEST_POLL_INTERVAL: Duration = Duration::from_millis(10);
const LOG_SETTLE_TIME: Duration = Duration::from_millis(5);
const LOG_TAIL_BYTES: usize = 4096;
const MEMORY_MIB_PER_CORE: i64 = 1769;
const MILLICORES_PER_CORE: i64 = 1000;
const MIN_CPU_MILLICORES: i64 = 100;
const BYTES_PER_MIB: i64 = 1024 * 1024;
const HANDLER_AUTHORITY: &str = "function";

type LogTail = Arc<Mutex<Vec<u8>>>;

pub struct MicrovmHost {
    firecracker: Arc<FirecrackerRuntime>,
    logs: Mutex<HashMap<String, LogTail>>,
    templates: Templates,
}

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn append_tail(tail: &mut Vec<u8>, chunk: &[u8]) {
    tail.extend_from_slice(chunk);
    let excess = tail.len().saturating_sub(LOG_TAIL_BYTES);
    tail.drain(..excess);
}

fn cpu_millicores(memory_mib: u32) -> i32 {
    let share = i64::from(memory_mib) * MILLICORES_PER_CORE / MEMORY_MIB_PER_CORE;
    share.max(MIN_CPU_MILLICORES) as i32
}

fn workload_spec(instance: &str, spec: &FunctionSpec) -> WorkloadSpec {
    let cpu_millicores = cpu_millicores(spec.memory_mib);
    let memory_bytes = i64::from(spec.memory_mib) * BYTES_PER_MIB;
    WorkloadSpec {
        workload_id: instance.to_string(),
        image: spec.image.clone(),
        cpu_millicores,
        cpu_limit_millicores: cpu_millicores.max(MILLICORES_PER_CORE as i32),
        memory_bytes,
        memory_limit_bytes: memory_bytes,
        env_vars: None,
        ports: None,
        volume_mounts: None,
        resource_group_id: None,
        resource_group_cidr: None,
        guest_ip: None,
        vm_spec: None,
        function: Some(FunctionBoot {
            runtime: spec.runtime,
            port: HANDLER_PORT,
        }),
    }
}

impl MicrovmHost {
    pub fn new(firecracker: Arc<FirecrackerRuntime>) -> Self {
        Self {
            firecracker,
            logs: Mutex::default(),
            templates: Templates::new(),
        }
    }

    async fn is_running(&self, instance: &str) -> bool {
        matches!(
            self.firecracker.inspect_status(instance).await.as_deref(),
            Ok("running")
        )
    }

    async fn connect(&self, instance: &str, port: u32) -> Result<UnixStream> {
        let deadline = Instant::now() + GUEST_BOOT_TIMEOUT;
        loop {
            match self.firecracker.connect_guest(instance, port).await {
                Ok(stream) => return Ok(stream),
                Err(e) if Instant::now() >= deadline || !self.is_running(instance).await => {
                    return Err(e).context("Function guest is not reachable")
                }
                Err(_) => tokio::time::sleep(GUEST_POLL_INTERVAL).await,
            }
        }
    }

    async fn configure(&self, instance: &str, spec: &FunctionSpec, archive: &[u8]) -> Result<()> {
        let cid = self.firecracker.guest_cid(instance).await?;
        let network = network::guest_network(cid).await;
        loop {
            let setup = guest_setup(spec, &network)?;
            match self.send_setup(instance, &setup, archive).await {
                Ok(()) => return Ok(()),
                Err(e) if !self.is_running(instance).await => return Err(e),
                Err(e) => {
                    debug!(instance = %instance, error = %format!("{e:#}"), "Repeating the function setup")
                }
            }
        }
    }

    async fn send_setup(&self, instance: &str, setup: &[u8], archive: &[u8]) -> Result<()> {
        let mut stream = self.greeted(instance).await?;
        let exchange = async {
            stream.write_u32(u32::try_from(setup.len())?).await?;
            stream.write_all(setup).await?;
            stream.write_u64(archive.len() as u64).await?;
            stream.write_all(archive).await?;
            stream.read_u8().await?;
            anyhow::Ok(())
        };
        timeout(SETUP_TIMEOUT, exchange)
            .await
            .context("Timed out sending the function setup")?
            .context("Guest rejected the function setup")
    }

    async fn greeted(&self, instance: &str) -> Result<UnixStream> {
        let mut stream = self.connect(instance, SETUP_PORT).await?;
        timeout(GREETING_TIMEOUT, stream.read_u8())
            .await
            .context("Guest did not greet in time")?
            .context("Guest closed the setup connection")?;
        Ok(stream)
    }

    fn follow_logs(&self, instance: &str) {
        let tail = LogTail::default();
        locked(&self.logs).insert(instance.to_string(), tail.clone());
        let mut stream = self.firecracker.logs(instance);
        tokio::spawn(async move {
            while let Some(Ok(chunk)) = stream.next().await {
                append_tail(&mut locked(&tail), &chunk);
            }
        });
    }

    async fn await_handler(&self, instance: &str) -> Result<()> {
        self.follow_logs(instance);
        self.connect(instance, INVOKE_PORT).await.map(drop)
    }

    async fn start_guest(
        &self,
        workload: &WorkloadSpec,
        rootfs: &Path,
        snapshot: Option<&Path>,
    ) -> Result<String> {
        let launched = self.firecracker.launch(workload, rootfs, snapshot).await;
        if launched.is_err() {
            self.firecracker
                .clean_up_failed_launch(&workload.workload_id)
                .await;
        }
        launched
    }

    async fn launch(
        &self,
        spec: &FunctionSpec,
        archive: &[u8],
        rootfs: &Path,
        snapshot: Option<&Path>,
    ) -> Result<String> {
        let instance = uuid::Uuid::new_v4().to_string();
        let workload = workload_spec(&instance, spec);
        let handle = self.start_guest(&workload, rootfs, snapshot).await?;
        let limit = snapshot.map_or(GUEST_BOOT_TIMEOUT, |_| RESTORE_TIMEOUT);
        let configured = timeout(limit, self.configure(&handle, spec, archive))
            .await
            .context("Guest was not set up in time")
            .flatten();
        if let Err(e) = configured {
            self.discard(&handle).await;
            return Err(e);
        }
        Ok(handle)
    }

    async fn launch_fastest(
        self: &Arc<Self>,
        spec: &FunctionSpec,
        archive: &[u8],
    ) -> Result<String> {
        let rootfs = self.firecracker.rootfs(&spec.image).await?;
        let key = template_key(&rootfs, spec);
        if let Some(snapshot) = self.templates.find(&key) {
            match self.launch(spec, archive, &rootfs, Some(&snapshot)).await {
                Ok(handle) => return Ok(handle),
                Err(e) => {
                    warn!(snapshot = %key, error = %format!("{e:#}"), "Function snapshot is unusable, booting instead");
                    self.templates.discard(&key);
                }
            }
        }
        let handle = self.launch(spec, archive, &rootfs, None).await?;
        self.build_template(spec, rootfs, key);
        Ok(handle)
    }

    fn build_template(self: &Arc<Self>, spec: &FunctionSpec, rootfs: PathBuf, key: String) {
        let needed = u64::from(spec.memory_mib) * TEMPLATE_MEMORY_HEADROOM * BYTES_PER_MIB as u64;
        if crate::system::memory().available_memory() < needed {
            return;
        }
        let workload = workload_spec(&uuid::Uuid::new_v4().to_string(), spec);
        let host = self.clone();
        tokio::spawn(async move {
            let Some(build) = host.templates.begin(&key) else {
                return;
            };
            match host.capture(&workload, &rootfs, build).await {
                Ok(()) => info!(snapshot = %key, "Function snapshot created"),
                Err(e) => {
                    warn!(snapshot = %key, error = %format!("{e:#}"), "Failed to create function snapshot");
                }
            }
        });
    }

    async fn capture(
        &self,
        workload: &WorkloadSpec,
        rootfs: &Path,
        build: Build<'_>,
    ) -> Result<()> {
        let directory = build.directory()?;
        let handle = self.start_guest(workload, rootfs, None).await?;
        let captured = async {
            self.greeted(&handle).await.map(drop)?;
            self.firecracker.capture(&handle, &directory).await
        }
        .await;
        self.discard(&handle).await;
        captured?;
        build.finish()
    }

    async fn discard(&self, instance: &str) {
        if let Err(e) = self.firecracker.remove(instance, false).await {
            warn!(instance = %instance, error = %e, "Failed to discard function instance");
        }
    }
}

fn template_key(rootfs: &Path, spec: &FunctionSpec) -> String {
    let image = rootfs.file_stem().unwrap_or_default().to_string_lossy();
    format!("{image}-{}-{}", spec.runtime.as_str(), spec.memory_mib)
}

fn guest_setup(spec: &FunctionSpec, network: &GuestNetwork) -> Result<Vec<u8>> {
    let mut entropy = [0u8; ENTROPY_BYTES];
    SystemRandom::new()
        .fill(&mut entropy)
        .map_err(|_| anyhow::anyhow!("no entropy available for the guest"))?;
    let mut env = spec.env.clone();
    env.insert("PORT".to_string(), HANDLER_PORT.to_string());
    let unix_time = SystemTime::now().duration_since(UNIX_EPOCH)?;
    serde_json::to_vec(&json!({
        "network": network,
        "env": env,
        "entropy": entropy,
        "unix_time_ms": u64::try_from(unix_time.as_millis())?,
    }))
    .context("Failed to serialize the function setup")
}

async fn exchange(stream: UnixStream, invocation: Invocation) -> Result<Reply> {
    let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
        .await
        .context("Failed to open the function connection")?;
    tokio::spawn(connection);

    let mut request = Request::builder()
        .method(invocation.method)
        .uri(invocation.path_and_query)
        .body(Body::from(invocation.body))
        .context("Invalid function request")?;
    *request.headers_mut() = guest_facing(&invocation.headers);
    request
        .headers_mut()
        .entry(header::HOST)
        .or_insert(HeaderValue::from_static(HANDLER_AUTHORITY));

    let (parts, body) = sender
        .send_request(request)
        .await
        .context("Function closed the connection")?
        .into_parts();
    let body = to_bytes(Body::new(body), MAX_PAYLOAD_BYTES)
        .await
        .context("Function response is incomplete or too large")?;
    Ok(Reply {
        status: parts.status,
        headers: client_facing(&parts.headers),
        body,
        log: Vec::new(),
    })
}

#[async_trait::async_trait]
impl InstanceHost for Arc<MicrovmHost> {
    fn ready(&self) -> bool {
        self.firecracker.has_adopted_running_vms()
    }

    async fn start(&self, spec: &FunctionSpec) -> Result<String, StartFailure> {
        let archive = STANDARD
            .decode(spec.code_base64.as_deref().unwrap_or_default())
            .context("Function code is not valid base64")?;
        let handle = self.launch_fastest(spec, &archive).await?;
        if let Err(error) = self.await_handler(&handle).await {
            let log = self.take_log(&handle);
            self.stop(&handle).await;
            return Err(StartFailure { error, log });
        }
        Ok(handle)
    }

    async fn is_alive(&self, instance: &str) -> bool {
        self.is_running(instance).await
    }

    async fn invoke(&self, instance: &str, invocation: Invocation) -> Result<Reply> {
        let stream = self.connect(instance, INVOKE_PORT).await?;
        let mut reply = exchange(stream, invocation).await?;
        ensure!(self.is_alive(instance).await, "Function instance exited");
        tokio::time::sleep(LOG_SETTLE_TIME).await;
        reply.log = self.take_log(instance);
        Ok(reply)
    }

    fn take_log(&self, instance: &str) -> Vec<u8> {
        locked(&self.logs)
            .get(instance)
            .map(|tail| std::mem::take(&mut *locked(tail)))
            .unwrap_or_default()
    }

    async fn stop(&self, instance: &str) {
        locked(&self.logs).remove(instance);
        if let Err(e) = self.firecracker.stop_workload(instance).await {
            warn!(instance = %instance, error = %e, "Failed to stop function instance");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::{HeaderMap, Method, StatusCode};
    use csfx_agent_api::functions::FunctionRuntime;

    fn spec(memory_mib: u32) -> FunctionSpec {
        FunctionSpec {
            runtime: FunctionRuntime::Nodejs,
            image: "node".to_string(),
            code_base64: None,
            env: HashMap::from([("PORT".to_string(), "1".to_string())]),
            memory_mib,
            timeout_seconds: 1,
        }
    }

    #[test]
    fn processor_share_follows_the_memory() {
        assert_eq!(cpu_millicores(128), 100);
        assert_eq!(cpu_millicores(1769), 1000);
        assert_eq!(cpu_millicores(3538), 2000);
        let workload = workload_spec("i", &spec(1769));
        assert_eq!(workload.vcpu_count(), 1);
        assert_eq!(workload.balloon_bytes(), 0);
        let small = workload_spec("i", &spec(128));
        assert_eq!(small.cpu_millicores, 100);
        assert_eq!(small.cpu_limit_millicores, 1000);
        assert!(workload.env_vars.is_none());
    }

    #[test]
    fn every_guest_gets_its_own_entropy_and_environment() {
        let network = GuestNetwork {
            ip: "100.64.0.2".to_string(),
            prefix: "30".to_string(),
            gateway: None,
            dns: None,
            search: ".".to_string(),
        };
        let setup = || -> serde_json::Value {
            serde_json::from_slice(&guest_setup(&spec(128), &network).unwrap()).unwrap()
        };
        let (first, second) = (setup(), setup());
        assert_ne!(first["entropy"], second["entropy"]);
        assert_eq!(first["entropy"].as_array().unwrap().len(), ENTROPY_BYTES);
        assert_eq!(first["env"]["PORT"], "8080");
        assert_eq!(first["network"]["ip"], "100.64.0.2");
    }

    #[test]
    fn snapshots_are_not_shared_between_sizes_or_images() {
        let key = |path: &str, memory| template_key(Path::new(path), &spec(memory));
        assert_eq!(key("/cache/abc.ext4", 128), "abc-nodejs-128");
        assert_ne!(key("/cache/abc.ext4", 128), key("/cache/abc.ext4", 256));
        assert_ne!(key("/cache/abc.ext4", 128), key("/cache/abd.ext4", 128));
    }

    #[test]
    fn only_the_end_of_a_long_log_is_kept() {
        let mut tail = vec![b'a'; LOG_TAIL_BYTES];
        append_tail(&mut tail, b"end");
        assert_eq!(tail.len(), LOG_TAIL_BYTES);
        assert!(tail.ends_with(b"aend"));
    }

    #[tokio::test]
    async fn requests_and_replies_cross_the_guest_connection() {
        let (agent, guest) = UnixStream::pair().unwrap();
        tokio::spawn(async move {
            let (mut read, mut write) = guest.into_split();
            let mut received = vec![0; 1024];
            let size = read.read(&mut received).await.unwrap();
            let text = String::from_utf8_lossy(&received[..size]).to_lowercase();
            assert!(text.starts_with("post /a?b=1 http/1.1"));
            assert!(text.contains("host: function"));
            assert!(text.ends_with("ping"));
            write
                .write_all(b"HTTP/1.1 201 Created\r\nx-csfx-function-outcome: failed\r\nx-own: 1\r\ncontent-length: 4\r\n\r\npong")
                .await
                .unwrap();
        });
        let reply = exchange(
            agent,
            Invocation {
                method: Method::POST,
                path_and_query: "/a?b=1".to_string(),
                headers: HeaderMap::new(),
                body: "ping".into(),
            },
        )
        .await
        .unwrap();
        assert_eq!(reply.status, StatusCode::CREATED);
        assert_eq!(&reply.body[..], b"pong");
        assert!(reply.headers.contains_key("x-own"));
        assert!(!reply.headers.contains_key("x-csfx-function-outcome"));
    }
}
