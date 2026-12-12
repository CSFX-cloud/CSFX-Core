use crate::models::workload::CreateWorkloadRequest;
use crate::services::scheduler::SchedulerService;
use shared::master_scheduling::masters_schedulable;

pub const NO_WORKER_NODES: &str = "no worker node is registered and masters do not accept this workload; enable master scheduling in the settings for single-node clusters";

impl SchedulerService {
    pub(crate) async fn ensure_placeable_on_some_node(
        &self,
        req: &CreateWorkloadRequest,
    ) -> Result<(), String> {
        let masters_open = masters_schedulable(&self.db)
            .await
            .map_err(|error| format!("Failed to read master scheduling setting: {error}"))?;
        if masters_open && !req.exclude_masters {
            return Ok(());
        }
        let has_workers = crate::db::agents::has_worker_agents(&self.db)
            .await
            .map_err(|error| format!("Failed to count worker nodes: {error}"))?;
        if has_workers {
            return Ok(());
        }
        Err(NO_WORKER_NODES.to_string())
    }
}
