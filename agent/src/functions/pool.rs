use anyhow::Result;
use csfx_agent_api::functions::{FunctionSpec, Outcome, START_ALLOWANCE_SECONDS};
use futures_util::future::join_all;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tracing::{info, warn};
use uuid::Uuid;

use super::payload::{Invocation, Reply};

const REAP_INTERVAL: Duration = Duration::from_secs(5);
const IDLE_TIMEOUT: Duration = Duration::from_secs(300);
const WARM_LEASE: Duration = Duration::from_secs(90);
const MEMORY_SHARE_DIVISOR: u64 = 4;
const MIN_FREE_MEMORY_MIB: u64 = 512;
const BYTES_PER_MIB: u64 = 1024 * 1024;
const MEMORY_VARIABLE: &str = "CSFX_FUNCTION_MEMORY_MIB";

pub struct StartFailure {
    pub error: anyhow::Error,
    pub log: Vec<u8>,
}

impl From<anyhow::Error> for StartFailure {
    fn from(error: anyhow::Error) -> Self {
        Self {
            error,
            log: Vec::new(),
        }
    }
}

#[async_trait::async_trait]
pub trait InstanceHost: Send + Sync + 'static {
    fn ready(&self) -> bool;
    async fn start(&self, spec: &FunctionSpec) -> Result<String, StartFailure>;
    async fn is_alive(&self, instance: &str) -> bool;
    async fn invoke(&self, instance: &str, invocation: Invocation) -> Result<Reply>;
    fn take_log(&self, instance: &str) -> Vec<u8>;
    async fn stop(&self, instance: &str);
}

pub struct MemoryBudget {
    total_mib: u64,
    available_mib: fn() -> u64,
}

impl MemoryBudget {
    pub fn of_node() -> Self {
        let share = crate::system::memory().total_memory() / BYTES_PER_MIB / MEMORY_SHARE_DIVISOR;
        let configured = std::env::var(MEMORY_VARIABLE)
            .ok()
            .and_then(|value| value.parse().ok());
        Self {
            total_mib: configured.unwrap_or(share),
            available_mib: || crate::system::memory().available_memory() / BYTES_PER_MIB,
        }
    }

    fn admits(&self, reserved_mib: u64, requested_mib: u64) -> bool {
        reserved_mib + requested_mib <= self.total_mib
            && (self.available_mib)() >= requested_mib + MIN_FREE_MEMORY_MIB
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Rejection {
    pub outcome: Outcome,
    pub instances: usize,
    pub log: Vec<u8>,
}

impl Rejection {
    fn new(outcome: Outcome, instances: usize) -> Self {
        Self {
            outcome,
            instances,
            log: Vec::new(),
        }
    }
}

struct Idle {
    instance: String,
    since: Instant,
}

struct Registered {
    spec: Arc<FunctionSpec>,
    idle: Vec<Idle>,
    instances: usize,
    warm: usize,
    warm_until: Instant,
    last_used: Instant,
}

impl Registered {
    fn new(spec: FunctionSpec) -> Self {
        let now = Instant::now();
        Self {
            spec: Arc::new(spec),
            idle: Vec::new(),
            instances: 0,
            warm: 0,
            warm_until: now,
            last_used: now,
        }
    }

    fn take_expired(&mut self, now: Instant) -> Vec<String> {
        let keep = if now < self.warm_until { self.warm } else { 0 };
        let surplus = self.instances.saturating_sub(keep);
        let expired = self
            .idle
            .iter()
            .take_while(|idle| now.duration_since(idle.since) >= IDLE_TIMEOUT)
            .count()
            .min(surplus);
        self.instances -= expired;
        self.idle
            .drain(..expired)
            .map(|idle| idle.instance)
            .collect()
    }

    fn is_unused(&self, now: Instant) -> bool {
        self.instances == 0
            && now >= self.warm_until
            && now.duration_since(self.last_used) >= IDLE_TIMEOUT
    }
}

type Versions = HashMap<Uuid, Registered>;

pub struct Served {
    pub reply: Reply,
    pub cold_start: bool,
}

pub struct FunctionPool<H> {
    host: H,
    budget: MemoryBudget,
    versions: Mutex<Versions>,
}

impl<H: InstanceHost> FunctionPool<H> {
    pub fn new(host: H, budget: MemoryBudget) -> Self {
        Self {
            host,
            budget,
            versions: Mutex::default(),
        }
    }

    fn versions(&self) -> MutexGuard<'_, Versions> {
        self.versions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn register(&self, version: Uuid, spec: FunctionSpec) {
        self.versions()
            .entry(version)
            .or_insert_with(|| Registered::new(spec));
    }

    pub async fn invoke(
        self: &Arc<Self>,
        version: Uuid,
        max_instances: usize,
        invocation: Invocation,
    ) -> Result<Served, Rejection> {
        let (instance, spec, cold_start) = self.acquire(version, max_instances).await?;
        let mut limit = Duration::from_secs(u64::from(spec.timeout_seconds));
        if cold_start {
            limit += Duration::from_secs(START_ALLOWANCE_SECONDS);
        }
        let outcome = match tokio::time::timeout(limit, self.host.invoke(&instance, invocation))
            .await
        {
            Ok(Ok(reply)) => {
                self.give_back(version, instance);
                return Ok(Served { reply, cold_start });
            }
            Ok(Err(e)) => {
                warn!(version = %version, instance = %instance, error = %format!("{e:#}"), "Function invocation failed");
                Outcome::Failed
            }
            Err(_) => {
                warn!(version = %version, instance = %instance, "Function invocation timed out");
                Outcome::TimedOut
            }
        };
        let log = self.host.take_log(&instance);
        let instances = self.forget_instance(version);
        self.stop_in_background(instance);
        Err(Rejection {
            outcome,
            instances,
            log,
        })
    }

    async fn acquire(
        self: &Arc<Self>,
        version: Uuid,
        max_instances: usize,
    ) -> Result<(String, Arc<FunctionSpec>, bool), Rejection> {
        while let Some((instance, spec)) = self.take_idle(version) {
            if self.host.is_alive(&instance).await {
                return Ok((instance, spec, false));
            }
            self.forget_instance(version);
            self.stop_in_background(instance);
        }
        let (instance, spec) = self.start(version, max_instances).await?;
        Ok((instance, spec, true))
    }

    fn take_idle(&self, version: Uuid) -> Option<(String, Arc<FunctionSpec>)> {
        let mut versions = self.versions();
        let entry = versions.get_mut(&version)?;
        let idle = entry.idle.pop()?;
        entry.last_used = Instant::now();
        Some((idle.instance, entry.spec.clone()))
    }

    async fn start(
        &self,
        version: Uuid,
        max_instances: usize,
    ) -> Result<(String, Arc<FunctionSpec>), Rejection> {
        let spec = self.reserve(version, max_instances)?;
        match self.host.start(&spec).await {
            Ok(instance) => Ok((instance, spec)),
            Err(failure) => {
                warn!(version = %version, error = %format!("{:#}", failure.error), "Function instance failed to start");
                Err(Rejection {
                    log: failure.log,
                    ..Rejection::new(Outcome::Failed, self.forget_instance(version))
                })
            }
        }
    }

    fn reserve(&self, version: Uuid, max_instances: usize) -> Result<Arc<FunctionSpec>, Rejection> {
        let mut versions = self.versions();
        let reserved_mib: u64 = versions
            .values()
            .map(|entry| entry.instances as u64 * u64::from(entry.spec.memory_mib))
            .sum();
        let Some(entry) = versions.get_mut(&version) else {
            return Err(Rejection::new(Outcome::Unregistered, 0));
        };
        entry.last_used = Instant::now();
        let requested_mib = u64::from(entry.spec.memory_mib);
        let refused = if entry.instances >= max_instances {
            Some(Outcome::InstanceLimit)
        } else if !self.host.ready() || !self.budget.admits(reserved_mib, requested_mib) {
            Some(Outcome::NodeCapacity)
        } else {
            None
        };
        if let Some(outcome) = refused {
            return Err(Rejection::new(outcome, entry.instances));
        }
        entry.instances += 1;
        Ok(entry.spec.clone())
    }

    fn give_back(&self, version: Uuid, instance: String) {
        if let Some(entry) = self.versions().get_mut(&version) {
            entry.idle.push(Idle {
                instance,
                since: Instant::now(),
            });
        }
    }

    fn forget_instance(&self, version: Uuid) -> usize {
        self.versions().get_mut(&version).map_or(0, |entry| {
            entry.instances = entry.instances.saturating_sub(1);
            entry.instances
        })
    }

    pub async fn keep_warm(
        self: &Arc<Self>,
        version: Uuid,
        wanted: usize,
    ) -> Result<(), Rejection> {
        let missing = {
            let mut versions = self.versions();
            let entry = versions
                .get_mut(&version)
                .ok_or(Rejection::new(Outcome::Unregistered, 0))?;
            entry.warm = wanted;
            entry.warm_until = Instant::now() + WARM_LEASE;
            wanted.saturating_sub(entry.instances)
        };
        let started = join_all((0..missing).map(|_| self.start_idle(version, wanted))).await;
        started.into_iter().collect()
    }

    async fn start_idle(&self, version: Uuid, wanted: usize) -> Result<(), Rejection> {
        let (instance, _) = self.start(version, wanted).await?;
        self.give_back(version, instance);
        Ok(())
    }

    pub async fn reap(self: Arc<Self>) {
        let mut tick = tokio::time::interval(REAP_INTERVAL);
        loop {
            tick.tick().await;
            let expired = self.take_expired(Instant::now());
            if !expired.is_empty() {
                info!(
                    instances = expired.len(),
                    "Stopping idle function instances"
                );
            }
            self.stop_all(&expired).await;
        }
    }

    pub async fn stop_idle(&self) {
        let idle: Vec<String> = self
            .versions()
            .values_mut()
            .flat_map(|entry| {
                entry.instances -= entry.idle.len();
                entry.idle.drain(..).map(|idle| idle.instance)
            })
            .collect();
        self.stop_all(&idle).await;
    }

    fn stop_in_background(self: &Arc<Self>, instance: String) {
        let pool = self.clone();
        tokio::spawn(async move { pool.host.stop(&instance).await });
    }

    async fn stop_all(&self, instances: &[String]) {
        join_all(instances.iter().map(|instance| self.host.stop(instance))).await;
    }

    fn take_expired(&self, now: Instant) -> Vec<String> {
        let mut versions = self.versions();
        let expired = versions
            .values_mut()
            .flat_map(|entry| entry.take_expired(now))
            .collect();
        versions.retain(|_, entry| !entry.is_unused(now));
        expired
    }
}

#[cfg(test)]
mod tests;
