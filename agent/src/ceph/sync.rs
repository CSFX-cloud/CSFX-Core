use csfx_agent_api::ceph::CephNodePlan;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;
use tracing::warn;

use super::apply::PLAN_PATH;
use super::report;
use crate::client::ApiClient;
use crate::master_join::{systemctl, write_file};

const APPLY_UNIT: &str = "csfx-ceph-apply.service";
const REAPPLY_INTERVAL: Duration = Duration::from_secs(600);

#[derive(Clone, Default)]
pub struct CephSync(Arc<SyncState>);

#[derive(Default)]
struct SyncState {
    applying: AtomicBool,
    last: Mutex<Option<Applied>>,
}

struct Applied {
    plan: CephNodePlan,
    at: Instant,
    succeeded: bool,
}

impl CephSync {
    pub async fn run(&self, client: &ApiClient) {
        match report::collect().await {
            Ok(report) => {
                if let Err(e) = client.report_storage(&report).await {
                    warn!(error = %e, "Failed to report node storage");
                }
            }
            Err(e) => warn!(error = %e, "Failed to collect node storage"),
        }
        let plan = match client.fetch_ceph_plan().await {
            Ok(Some(plan)) => plan,
            Ok(None) => return,
            Err(e) => {
                warn!(error = %e, "Failed to fetch ceph plan");
                return;
            }
        };
        if self.0.applying.load(Ordering::Acquire) || !self.due(&plan).await {
            return;
        }
        let contents = match serde_json::to_string(&plan) {
            Ok(contents) => contents,
            Err(e) => {
                warn!(error = %e, "Failed to encode ceph plan");
                return;
            }
        };
        if let Err(e) = write_file(PLAN_PATH, &contents, 0o600) {
            warn!(error = %e, "Failed to store ceph plan");
            return;
        }
        self.spawn_apply(plan);
    }

    async fn due(&self, plan: &CephNodePlan) -> bool {
        match &*self.0.last.lock().await {
            Some(last) => {
                last.plan != *plan || !last.succeeded || last.at.elapsed() >= REAPPLY_INTERVAL
            }
            None => true,
        }
    }

    fn spawn_apply(&self, plan: CephNodePlan) {
        self.0.applying.store(true, Ordering::Release);
        let state = self.0.clone();
        tokio::spawn(async move {
            let outcome = systemctl("start", APPLY_UNIT).await;
            if let Err(e) = &outcome {
                warn!(error = %e, "Ceph plan not fully applied, retrying on the next pass");
            }
            *state.last.lock().await = Some(Applied {
                plan,
                at: Instant::now(),
                succeeded: outcome.is_ok(),
            });
            state.applying.store(false, Ordering::Release);
        });
    }
}
