use crate::models::workload::CreateWorkloadRequest;
use crate::services::scheduler::{request_volume_ids, SchedulerService};
use shared::bootstrap_tokens::ROLE_MASTER;
use shared::master_scheduling::masters_schedulable;

pub const NO_WORKER_NODES: &str = "no worker node is registered and masters are protected; enable workloads on masters in the cluster settings";
pub const NO_WORKER_FOR_EXCLUDED: &str =
    "this workload never runs on masters and no worker node is online; add a worker node";
pub const VOLUME_ON_PROTECTED_MASTER: &str =
    "a mounted volume is attached to a master that does not accept this workload";

pub fn is_placement_refusal(error: &str) -> bool {
    [
        NO_WORKER_NODES,
        NO_WORKER_FOR_EXCLUDED,
        VOLUME_ON_PROTECTED_MASTER,
    ]
    .contains(&error)
}

fn missing_worker(exclude_masters: bool, masters_open: bool, workers: u64) -> Option<&'static str> {
    if workers > 0 || (masters_open && !exclude_masters) {
        return None;
    }
    if exclude_masters {
        return Some(NO_WORKER_FOR_EXCLUDED);
    }
    Some(NO_WORKER_NODES)
}

impl SchedulerService {
    pub(crate) async fn ensure_placeable_on_some_node(
        &self,
        exclude_masters: bool,
    ) -> Result<(), String> {
        let masters_open = self.masters_open().await?;
        let workers = crate::db::agents::count_workers(&self.db, exclude_masters)
            .await
            .map_err(|error| format!("Failed to count worker nodes: {error}"))?;
        match missing_worker(exclude_masters, masters_open, workers) {
            Some(reason) => Err(reason.to_string()),
            None => Ok(()),
        }
    }

    pub(crate) async fn ensure_volume_node_accepts(
        &self,
        req: &CreateWorkloadRequest,
    ) -> Result<(), String> {
        let Some(agent_id) = self
            .resolve_volume_affinity(&request_volume_ids(req), None)
            .await?
        else {
            return Ok(());
        };
        let role = crate::db::agents::get_role(&self.db, agent_id)
            .await
            .map_err(|error| format!("Failed to read node role: {error}"))?;
        if role.as_deref() != Some(ROLE_MASTER) {
            return Ok(());
        }
        if self.masters_open().await? && !req.exclude_masters {
            return Ok(());
        }
        Err(VOLUME_ON_PROTECTED_MASTER.to_string())
    }

    async fn masters_open(&self) -> Result<bool, String> {
        masters_schedulable(&self.db)
            .await
            .map_err(|error| format!("Failed to read master scheduling setting: {error}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protected_masters_without_workers_refuse_workloads() {
        assert_eq!(missing_worker(false, false, 0), Some(NO_WORKER_NODES));
    }

    #[test]
    fn excluded_workloads_are_refused_even_when_masters_are_open() {
        assert_eq!(missing_worker(true, true, 0), Some(NO_WORKER_FOR_EXCLUDED));
    }

    #[test]
    fn open_masters_or_any_worker_allow_placement() {
        assert_eq!(missing_worker(false, true, 0), None);
        assert_eq!(missing_worker(true, false, 1), None);
    }
}
