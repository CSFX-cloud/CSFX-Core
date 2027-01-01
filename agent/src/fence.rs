use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

const DEFAULT_FENCE_AFTER_SECS: u64 = 150;
const MINORITY_CONFIRMATION: Duration = Duration::from_secs(60);

struct Contact {
    last: Instant,
    minority_since: Option<Instant>,
    fenced: bool,
}

pub struct FenceGuard {
    fence_after: Option<Duration>,
    contact: Mutex<Contact>,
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
            contact: Mutex::new(Contact {
                last: now,
                minority_since: None,
                fenced: false,
            }),
        }
    }

    pub fn record_contact(&self, requested_at: Instant) {
        let mut contact = self.contact();
        contact.last = contact.last.max(requested_at);
        contact.minority_since = None;
        contact.fenced = false;
    }

    pub fn is_fenced(&self) -> bool {
        self.contact().fenced
    }

    pub fn needs_probe(&self, now: Instant) -> bool {
        let contact = self.contact();
        !contact.fenced
            && self.fence_after.is_some_and(|limit| {
                now.duration_since(contact.last) >= limit.saturating_sub(MINORITY_CONFIRMATION)
            })
    }

    pub fn record_probe(&self, probed_at: Instant, in_minority: bool) -> bool {
        let Some(limit) = self.fence_after else {
            return false;
        };
        let mut contact = self.contact();
        if !in_minority {
            contact.minority_since = None;
            return false;
        }
        let since = *contact.minority_since.get_or_insert(probed_at);
        let due = probed_at.duration_since(contact.last) >= limit
            && probed_at.duration_since(since) >= MINORITY_CONFIRMATION;
        if contact.fenced || !due {
            return false;
        }
        contact.fenced = true;
        true
    }

    fn contact(&self) -> MutexGuard<'_, Contact> {
        self.contact.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(start: Instant, secs: u64) -> Instant {
        start + Duration::from_secs(secs)
    }

    #[test]
    fn a_lasting_minority_fences_at_the_limit() {
        let start = Instant::now();
        let guard = FenceGuard::new(150, start);

        assert!(!guard.needs_probe(after(start, 89)));
        assert!(guard.needs_probe(after(start, 90)));
        assert!(!guard.record_probe(after(start, 90), true));
        assert!(!guard.record_probe(after(start, 149), true));
        assert!(guard.record_probe(after(start, 150), true));
        assert!(guard.is_fenced());
        assert!(!guard.needs_probe(after(start, 160)));
    }

    #[test]
    fn a_reachable_majority_never_fences() {
        let start = Instant::now();
        let guard = FenceGuard::new(150, start);

        for secs in (90..1800).step_by(10) {
            assert!(!guard.record_probe(after(start, secs), false));
        }
        assert!(!guard.is_fenced());
    }

    #[test]
    fn a_short_mesh_interruption_during_an_outage_does_not_fence() {
        let start = Instant::now();
        let guard = FenceGuard::new(150, start);

        assert!(!guard.record_probe(after(start, 600), true));
        assert!(!guard.record_probe(after(start, 650), true));
        assert!(!guard.record_probe(after(start, 655), false));
        assert!(!guard.record_probe(after(start, 660), true));
        assert!(!guard.record_probe(after(start, 719), true));
        assert!(guard.record_probe(after(start, 720), true));
    }

    #[test]
    fn only_contact_lifts_the_fence() {
        let start = Instant::now();
        let guard = FenceGuard::new(150, start);
        guard.record_probe(after(start, 90), true);
        assert!(guard.record_probe(after(start, 150), true));

        guard.record_probe(after(start, 160), false);
        assert!(guard.is_fenced());

        guard.record_contact(after(start, 170));
        assert!(!guard.is_fenced());
        assert!(!guard.needs_probe(after(start, 259)));
    }

    #[test]
    fn zero_disables_fencing() {
        let start = Instant::now();
        let guard = FenceGuard::new(0, start);

        assert!(!guard.needs_probe(after(start, 10_000)));
        guard.record_probe(after(start, 10_000), true);
        assert!(!guard.record_probe(after(start, 20_000), true));
    }
}
