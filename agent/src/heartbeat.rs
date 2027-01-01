use std::future::Future;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, TryLockError};
use std::time::{Duration, Instant};
use tokio::sync::Notify;
use tracing::{error, info, warn};

use crate::reconcile::Reconciler;
use crate::system::{LiveMetricsCollector, SystemMetrics};
use crate::{backoff, client, config, isolation, ssh_control, ssh_trust, update_watch};

const FENCE_CHECK_INTERVAL: Duration = Duration::from_secs(10);
const COLLECT_TIMEOUT: Duration = Duration::from_secs(4);
const SSH_ACCESS_TIMEOUT: Duration = Duration::from_secs(10);
const HEARTBEAT_BACKOFF_CAP: Duration = Duration::from_secs(60);

#[derive(Clone)]
struct Heartbeat {
    reconciler: Reconciler,
    metrics: Arc<Mutex<LiveMetricsCollector>>,
    failures: Arc<AtomicU32>,
}

impl Heartbeat {
    fn new(reconciler: Reconciler) -> Self {
        Self {
            reconciler,
            metrics: Arc::new(Mutex::new(LiveMetricsCollector::new())),
            failures: Arc::default(),
        }
    }

    fn failures(&self) -> u32 {
        self.failures.load(Ordering::SeqCst)
    }

    async fn tick(&self) {
        let (statuses, metrics) = tokio::join!(
            within(
                COLLECT_TIMEOUT,
                "workload statuses",
                self.reconciler.container_statuses()
            ),
            within(COLLECT_TIMEOUT, "metrics", self.sample_metrics()),
        );
        self.send(statuses, metrics.flatten()).await;
    }

    async fn sample_metrics(&self) -> Option<SystemMetrics> {
        let collector = Arc::clone(&self.metrics);
        let sampled = tokio::task::spawn_blocking(move || match collector.try_lock() {
            Ok(mut collector) => Some(collector.sample()),
            Err(TryLockError::Poisoned(poisoned)) => Some(poisoned.into_inner().sample()),
            Err(TryLockError::WouldBlock) => None,
        })
        .await;
        sampled
            .inspect_err(|error| error!(error = %error, "metrics collection task failed"))
            .ok()
            .flatten()
    }

    async fn send(
        &self,
        statuses: Option<Vec<client::ContainerStatus>>,
        metrics: Option<SystemMetrics>,
    ) {
        let requested_at = Instant::now();
        let reconciler = &self.reconciler;
        let result = reconciler
            .client
            .heartbeat(reconciler.agent_id, statuses, metrics)
            .await;
        match result {
            Ok(response) => self.on_success(response, requested_at).await,
            Err(error) => self.on_failure(error),
        }
    }

    async fn on_success(&self, response: client::HeartbeatResponse, requested_at: Instant) {
        let agent_id = self.reconciler.agent_id;
        self.reconciler.fence.record_contact(requested_at);
        let failures = self.failures.swap(0, Ordering::SeqCst);
        if failures > 0 {
            info!(agent_id = %agent_id, failures, "Heartbeat recovered");
        }

        info!(
            agent_id = %agent_id,
            releases = response.worker_releases.len(),
            "heartbeat ok"
        );

        within(
            SSH_ACCESS_TIMEOUT,
            "ssh access",
            apply_ssh_access(&response),
        )
        .await;

        adopt_advertised_gateway(
            self.reconciler.client.gateway_url(),
            response.gateway_url.as_deref(),
        );

        if !response.worker_releases.is_empty() {
            tokio::spawn(update_watch::handle(agent_id, response.worker_releases));
        }
    }

    fn on_failure(&self, error: anyhow::Error) {
        let agent_id = self.reconciler.agent_id;
        let failures = self.failures.fetch_add(1, Ordering::SeqCst) + 1;
        warn!(agent_id = %agent_id, failures, error = %error, "Heartbeat failed");
    }
}

async fn within<T>(limit: Duration, step: &str, work: impl Future<Output = T>) -> Option<T> {
    tokio::time::timeout(limit, work)
        .await
        .inspect_err(|_| warn!(step, limit = ?limit, "Heartbeat step took too long, skipping it"))
        .ok()
}

async fn apply_ssh_access(response: &client::HeartbeatResponse) {
    if let Some(signed) = response.signed_ssh_trust.as_deref() {
        ssh_trust::hand_over(signed).await;
    }
    if ssh_control::control_enabled() {
        ssh_control::apply(response.ssh_enabled).await;
    }
}

async fn send_periodically(heartbeat: Heartbeat, period: Duration, state_changed: Arc<Notify>) {
    let mut next = tokio::time::Instant::now() + backoff::jitter(period);
    loop {
        tokio::select! {
            _ = tokio::time::sleep_until(next) => {}
            _ = state_changed.notified() => {}
        }
        let started = tokio::time::Instant::now();
        heartbeat.tick().await;
        next = started + next_tick_delay(period, heartbeat.failures());
    }
}

async fn watch_fence(reconciler: Reconciler) {
    let mut interval = tokio::time::interval(FENCE_CHECK_INTERVAL);
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        interval.tick().await;
        check_fence(&reconciler, Instant::now()).await;
    }
}

async fn check_fence(reconciler: &Reconciler, now: Instant) {
    let fence = &reconciler.fence;
    if fence.needs_probe(now) && fence.record_probe(now, isolation::in_mesh_minority().await) {
        warn!(agent_id = %reconciler.agent_id, "Isolated from control plane and mesh majority, self-fencing all workloads");
    }
    if fence.is_fenced() {
        reconciler.fence_all().await;
    }
}

fn next_tick_delay(period: Duration, failure_count: u32) -> Duration {
    if failure_count == 0 {
        return period;
    }
    backoff::equal_jitter(period, HEARTBEAT_BACKOFF_CAP.max(period), failure_count)
}

fn adopt_advertised_gateway(current: &str, advertised: Option<&str>) {
    let Some(advertised) =
        advertised.filter(|url| *url != current && !config::is_loopback_url(current))
    else {
        return;
    };
    match config::save_gateway_override(advertised) {
        Ok(()) => info!(gateway_url = %advertised, "Adopted advertised gateway address"),
        Err(e) => warn!(error = %e, "Failed to store advertised gateway address"),
    }
}

pub async fn run(
    reconciler: Reconciler,
    interval_secs: u64,
    mut assignment_signal: tokio::sync::mpsc::UnboundedReceiver<()>,
) {
    let period = Duration::from_secs(interval_secs.max(1));
    let mut interval = tokio::time::interval_at(
        tokio::time::Instant::now() + backoff::jitter(period),
        period,
    );
    let completed = Arc::clone(&reconciler.starts.completed);
    let agent_id = reconciler.agent_id;
    tokio::spawn(watch_fence(reconciler.clone()));
    let heartbeat = Heartbeat::new(reconciler.clone());
    let state_changed = Arc::new(Notify::new());
    tokio::spawn(send_periodically(
        heartbeat.clone(),
        period,
        Arc::clone(&state_changed),
    ));

    loop {
        let mut is_periodic = false;
        tokio::select! {
            _ = interval.tick() => is_periodic = true,
            signal = assignment_signal.recv() => {
                if signal.is_none() {
                    warn!(agent_id = %agent_id, "assignment signal channel closed");
                    continue;
                }
                while assignment_signal.try_recv().is_ok() {}
                info!(agent_id = %agent_id, "assignment push received, reconciling immediately");
                interval.reset();
            }
            _ = completed.notified() => interval.reset(),
            _ = tokio::signal::ctrl_c() => {
                info!("Shutdown signal received");
                break;
            }
        }
        if !reconciler.fence.is_fenced() {
            reconciler.reconcile().await;
        }
        if !is_periodic {
            state_changed.notify_one();
        }
        reconciler.push_workload_stats().await;
        interval.reset_after(next_tick_delay(period, heartbeat.failures()));
    }

    let failures = heartbeat.failures();
    if failures > 0 {
        error!(
            failures,
            "Agent shutting down with unresolved heartbeat failures"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fence::FenceGuard;
    use crate::reconcile::fixtures::{local_state, reconciler, serve};
    use axum::routing::{get, post};
    use axum::Router;
    use std::sync::atomic::AtomicUsize;

    const HEARTBEAT_ROUTE: &str = "/api/registry/agents/{id}/heartbeat";

    struct TickOutcome {
        failures: u32,
        heartbeats: usize,
    }

    async fn run_tick(
        response: Option<serde_json::Value>,
        guard: Arc<FenceGuard>,
        starting_failures: u32,
    ) -> TickOutcome {
        let _tools = crate::testing::FakeTools::install(&[("ip", "exit 0")]);
        let heartbeats = Arc::new(AtomicUsize::new(0));
        let counter = heartbeats.clone();
        let app = Router::new().route(
            HEARTBEAT_ROUTE,
            post(move || {
                let counter = counter.clone();
                let response = response.clone();
                async move {
                    counter.fetch_add(1, Ordering::SeqCst);
                    match response {
                        Some(body) => Ok(axum::Json(body)),
                        None => Err(axum::http::StatusCode::SERVICE_UNAVAILABLE),
                    }
                }
            }),
        );
        let heartbeat = Heartbeat::new(Reconciler {
            fence: guard,
            ..reconciler(serve(app).await, local_state())
        });
        heartbeat
            .failures
            .store(starting_failures, Ordering::SeqCst);

        heartbeat.tick().await;

        TickOutcome {
            failures: heartbeat.failures(),
            heartbeats: heartbeats.load(Ordering::SeqCst),
        }
    }

    async fn reconciles_after_heartbeats(
        guard: Arc<FenceGuard>,
        beats: usize,
        status: axum::http::StatusCode,
    ) -> usize {
        let _tools = crate::testing::FakeTools::install(&[("ip", "exit 0")]);
        let heartbeats = Arc::new(AtomicUsize::new(0));
        let reconciles = Arc::new(AtomicUsize::new(0));
        let (beat, pass) = (heartbeats.clone(), reconciles.clone());
        let app = Router::new()
            .route(
                "/api/agents/self/volumes",
                get(move || {
                    pass.fetch_add(1, Ordering::SeqCst);
                    std::future::pending::<()>()
                }),
            )
            .route(
                HEARTBEAT_ROUTE,
                post(move || {
                    beat.fetch_add(1, Ordering::SeqCst);
                    async move { (status, axum::Json(serde_json::json!({}))) }
                }),
            );
        let reconciler = Reconciler {
            fence: guard,
            ..reconciler(serve(app).await, local_state())
        };
        let (_signal, assignments) = tokio::sync::mpsc::unbounded_channel();
        let beating = async {
            while heartbeats.load(Ordering::SeqCst) < beats {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        tokio::select! {
            _ = run(reconciler, 1, assignments) => panic!("the agent loop ended"),
            beaten = tokio::time::timeout(Duration::from_secs(20), beating) => beaten.unwrap(),
        }
        reconciles.load(Ordering::SeqCst)
    }

    #[tokio::test]
    async fn a_hanging_reconcile_does_not_hold_back_heartbeats() {
        let guard = Arc::new(FenceGuard::new(0, Instant::now()));

        let status = axum::http::StatusCode::OK;
        assert_eq!(reconciles_after_heartbeats(guard, 4, status).await, 1);
    }

    #[tokio::test]
    async fn a_fenced_node_sends_heartbeats_without_reconciling() {
        let start = Instant::now() - Duration::from_secs(120);
        let guard = Arc::new(FenceGuard::new(1, start));
        guard.record_probe(start, true);
        assert!(guard.record_probe(start + Duration::from_secs(60), true));

        let status = axum::http::StatusCode::SERVICE_UNAVAILABLE;
        assert_eq!(reconciles_after_heartbeats(guard, 2, status).await, 0);
    }

    #[tokio::test]
    async fn steps_that_hang_are_skipped() {
        let hanging = std::future::pending::<()>();
        assert!(within(Duration::from_millis(10), "test", hanging)
            .await
            .is_none());
        assert_eq!(
            within(Duration::from_secs(1), "test", async { 7 }).await,
            Some(7)
        );
    }

    #[tokio::test]
    async fn successful_heartbeats_reset_failures() {
        let guard = Arc::new(FenceGuard::new(0, Instant::now()));
        let outcome = run_tick(Some(serde_json::json!({})), guard, 2).await;

        assert_eq!(outcome.heartbeats, 1);
        assert_eq!(outcome.failures, 0);
    }

    #[tokio::test]
    async fn failed_heartbeats_are_counted() {
        let guard = Arc::new(FenceGuard::new(0, Instant::now()));
        let outcome = run_tick(None, guard, 1).await;

        assert_eq!(outcome.heartbeats, 1);
        assert_eq!(outcome.failures, 2);
    }

    #[tokio::test]
    async fn an_unavailable_response_is_not_a_contact() {
        let guard = Arc::new(FenceGuard::new(
            150,
            Instant::now() - Duration::from_secs(100),
        ));

        run_tick(None, guard.clone(), 0).await;
        assert!(guard.needs_probe(Instant::now()));

        run_tick(Some(serde_json::json!({})), guard.clone(), 0).await;
        assert!(!guard.needs_probe(Instant::now()));
    }

    #[tokio::test]
    async fn an_accepted_heartbeat_lifts_the_fence() {
        let start = Instant::now() - Duration::from_secs(120);
        let guard = Arc::new(FenceGuard::new(1, start));
        guard.record_probe(start, true);
        assert!(guard.record_probe(start + Duration::from_secs(60), true));

        let rejected = run_tick(None, guard.clone(), 0).await;
        assert_eq!(rejected.heartbeats, 1);
        assert!(guard.is_fenced());

        let accepted = run_tick(Some(serde_json::json!({})), guard.clone(), 1).await;
        assert_eq!(accepted.heartbeats, 1);
        assert!(!guard.is_fenced());
    }

    #[test]
    fn heartbeat_backoff_is_bounded() {
        let period = Duration::from_secs(30);
        assert_eq!(next_tick_delay(period, 0), period);
        for failures in 1..50 {
            let delay = next_tick_delay(period, failures);
            assert!(delay >= period && delay <= HEARTBEAT_BACKOFF_CAP);
        }
    }

    #[test]
    fn loopback_gateways_do_not_adopt_advertised_addresses() {
        adopt_advertised_gateway("http://127.0.0.1:8000", Some("https://other"));
        adopt_advertised_gateway("https://same", Some("https://same"));
        adopt_advertised_gateway("https://gw", None);
    }
}
