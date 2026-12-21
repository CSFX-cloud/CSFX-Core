use std::future::Future;
use std::time::{Duration, Instant};

use crate::isolation::{self, IsolationVerdict, Verdict};

const DEFAULT_FENCE_AFTER_SECS: u64 = 150;

pub struct FenceGuard {
    fence_after: Option<Duration>,
    last_contact: Instant,
    fenced: bool,
}

impl FenceGuard {
    pub fn from_env() -> Self {
        let secs = std::env::var("CSFX_SELF_FENCE_SECS")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(DEFAULT_FENCE_AFTER_SECS);
        Self::new(secs, Instant::now())
    }

    pub fn new(fence_after_secs: u64, now: Instant) -> Self {
        Self {
            fence_after: (fence_after_secs > 0).then(|| Duration::from_secs(fence_after_secs)),
            last_contact: now,
            fenced: false,
        }
    }

    pub fn record_contact(&mut self, now: Instant) {
        self.last_contact = now;
        self.fenced = false;
    }

    pub fn record_isolation(&mut self, now: Instant) -> bool {
        if !self.is_due(now) {
            return false;
        }
        self.fenced = true;
        true
    }

    fn is_due(&self, now: Instant) -> bool {
        !self.fenced
            && self
                .fence_after
                .is_some_and(|limit| now.duration_since(self.last_contact) >= limit)
    }

    pub async fn should_fence(
        &mut self,
        error: &anyhow::Error,
        verdict: &IsolationVerdict,
    ) -> bool {
        if !is_unreachable(error) {
            self.record_contact(Instant::now());
            return false;
        }
        let sampled = isolation::sampled_verdict(verdict).await;
        self.judge(sampled, isolation::isolated_from_all_peers())
            .await
    }

    async fn judge(&mut self, sampled: Verdict, confirmation: impl Future<Output = bool>) -> bool {
        if !sampled.isolated {
            self.record_contact(sampled.probed_at);
            return false;
        }
        if !self.is_due(Instant::now()) {
            return false;
        }
        if !confirmation.await {
            self.record_contact(Instant::now());
            return false;
        }
        self.record_isolation(Instant::now())
    }
}

pub fn is_unreachable(error: &anyhow::Error) -> bool {
    error
        .chain()
        .filter_map(|cause| cause.downcast_ref::<reqwest::Error>())
        .any(|cause| cause.is_connect() || cause.is_timeout())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fences_once_after_limit_since_last_contact() {
        let start = Instant::now();
        let mut guard = FenceGuard::new(60, start);
        assert!(!guard.record_isolation(start + Duration::from_secs(59)));
        assert!(guard.record_isolation(start + Duration::from_secs(60)));
        assert!(!guard.record_isolation(start + Duration::from_secs(90)));
    }

    #[test]
    fn contact_restarts_the_clock() {
        let start = Instant::now();
        let mut guard = FenceGuard::new(60, start);
        guard.record_contact(start + Duration::from_secs(100));
        assert!(!guard.record_isolation(start + Duration::from_secs(159)));
        assert!(guard.record_isolation(start + Duration::from_secs(160)));
    }

    #[test]
    fn zero_disables_fencing() {
        let start = Instant::now();
        let mut guard = FenceGuard::new(0, start);
        assert!(!guard.record_isolation(start + Duration::from_secs(10_000)));
    }

    fn verdict(probed_at: Instant, isolated: bool) -> Verdict {
        Verdict {
            probed_at,
            isolated,
        }
    }

    fn overdue_guard() -> FenceGuard {
        FenceGuard::new(60, Instant::now() - Duration::from_secs(120))
    }

    #[tokio::test]
    async fn a_silent_sample_fences_only_after_all_peers_are_silent() {
        let sampled = verdict(Instant::now(), true);
        assert!(overdue_guard().judge(sampled, async { true }).await);
        let mut guard = overdue_guard();
        assert!(!guard.judge(sampled, async { false }).await);
        assert!(!guard.is_due(Instant::now()));
    }

    #[tokio::test]
    async fn all_peers_are_not_probed_before_the_limit() {
        let mut guard = FenceGuard::new(60, Instant::now());
        let sampled = verdict(Instant::now(), true);
        assert!(
            !guard
                .judge(sampled, async { panic!("full probe before the limit") })
                .await
        );
    }

    #[tokio::test]
    async fn a_reachable_sample_restarts_the_clock_at_probe_time() {
        let probed_at = Instant::now() - Duration::from_secs(90);
        let mut guard = overdue_guard();
        assert!(!guard.judge(verdict(probed_at, false), async { true }).await);
        assert!(guard.is_due(Instant::now()));
    }

    #[tokio::test]
    async fn refused_connections_are_unreachable() {
        let error = reqwest::Client::new()
            .get("http://127.0.0.1:1")
            .send()
            .await
            .unwrap_err();
        assert!(is_unreachable(&anyhow::Error::new(error).context("send")));
    }

    #[test]
    fn http_status_failures_are_not_unreachable() {
        assert!(!is_unreachable(&anyhow::anyhow!(
            "Heartbeat failed status=503"
        )));
    }
}
