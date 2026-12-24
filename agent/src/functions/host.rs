use anyhow::{ensure, Context, Result};
use axum::body::{to_bytes, Body};
use axum::http::{header, HeaderValue, Request};
use base64::{engine::general_purpose::STANDARD, Engine};
use csfx_agent_api::functions::{FunctionSpec, MAX_PAYLOAD_BYTES};
use futures_util::StreamExt;
use hyper_util::rt::TokioIo;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;
use tokio::time::Instant;
use tracing::warn;

use super::payload::{client_facing, guest_facing, Invocation, Reply};
use super::pool::{InstanceHost, StartFailure};
use crate::firecracker::runtime::FirecrackerRuntime;
use crate::runtime::Runtime;
use crate::spec::{FunctionBoot, WorkloadSpec};

const CODE_PORT: u32 = 10005;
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
    let mut env = spec.env.clone();
    env.insert("PORT".to_string(), HANDLER_PORT.to_string());
    WorkloadSpec {
        workload_id: instance.to_string(),
        image: spec.image.clone(),
        cpu_millicores,
        cpu_limit_millicores: cpu_millicores.max(MILLICORES_PER_CORE as i32),
        memory_bytes,
        memory_limit_bytes: memory_bytes,
        env_vars: Some(env),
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
        }
    }

    async fn connect(&self, instance: &str, port: u32) -> Result<UnixStream> {
        let deadline = Instant::now() + GUEST_BOOT_TIMEOUT;
        loop {
            match self.firecracker.connect_guest(instance, port).await {
                Ok(stream) => return Ok(stream),
                Err(e) if Instant::now() >= deadline || !self.is_alive(instance).await => {
                    return Err(e).context("Function guest is not reachable")
                }
                Err(_) => tokio::time::sleep(GUEST_POLL_INTERVAL).await,
            }
        }
    }

    async fn deliver_code(&self, instance: &str, archive: &[u8]) -> Result<()> {
        let mut stream = self.connect(instance, CODE_PORT).await?;
        stream
            .write_u64(archive.len() as u64)
            .await
            .context("Failed to send code size")?;
        stream
            .write_all(archive)
            .await
            .context("Failed to send function code")?;
        stream
            .read_u8()
            .await
            .context("Guest rejected the function code")?;
        Ok(())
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

    async fn boot(&self, instance: &str, spec: &FunctionSpec, archive: &[u8]) -> Result<()> {
        if spec.code_base64.is_some() {
            self.deliver_code(instance, archive).await?;
        }
        self.follow_logs(instance);
        let probe = self.connect(instance, INVOKE_PORT).await?;
        drop(probe);
        Ok(())
    }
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
impl InstanceHost for MicrovmHost {
    fn ready(&self) -> bool {
        self.firecracker.has_adopted_running_vms()
    }

    async fn start(&self, spec: &FunctionSpec) -> Result<String, StartFailure> {
        let archive = STANDARD
            .decode(spec.code_base64.as_deref().unwrap_or_default())
            .context("Function code is not valid base64")?;
        let instance = uuid::Uuid::new_v4().to_string();
        let handle = self
            .firecracker
            .start_workload(&workload_spec(&instance, spec))
            .await?;
        if let Err(error) = self.boot(&handle, spec, &archive).await {
            let log = self.take_log(&handle);
            self.stop(&handle).await;
            return Err(StartFailure { error, log });
        }
        Ok(handle)
    }

    async fn is_alive(&self, instance: &str) -> bool {
        matches!(
            self.firecracker.inspect_status(instance).await.as_deref(),
            Ok("running")
        )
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
        assert_eq!(workload.env_vars.unwrap()["PORT"], "8080");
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
