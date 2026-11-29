use std::path::Path;
use std::time::Duration;
use tracing::{info, warn};

use super::{is_unit_active, query_vm_status, unit_name, QmpClient};

const POWERDOWN_TIMEOUT: Duration = Duration::from_secs(60);
const POWERDOWN_POLL_INTERVAL: Duration = Duration::from_millis(500);

pub(super) async fn power_down_guest(workload_id: &str, qmp_socket_path: &Path) {
    if query_vm_status(qmp_socket_path).await.as_deref() != Some("running") {
        return;
    }
    if let Err(e) = request_powerdown(qmp_socket_path).await {
        warn!(workload_id = %workload_id, error = %e, "Failed to request guest powerdown");
        return;
    }
    let unit = unit_name(workload_id);
    let halted = tokio::time::timeout(POWERDOWN_TIMEOUT, async {
        while is_unit_active(&unit).await {
            tokio::time::sleep(POWERDOWN_POLL_INTERVAL).await;
        }
    })
    .await;
    match halted {
        Ok(()) => info!(workload_id = %workload_id, "Guest powered down"),
        Err(_) => {
            warn!(workload_id = %workload_id, "Guest did not power down in time, stopping unit")
        }
    }
}

async fn request_powerdown(qmp_socket_path: &Path) -> anyhow::Result<()> {
    let mut client = QmpClient::connect(&qmp_socket_path.display().to_string()).await?;
    client.send_command("system_powerdown", None).await?;
    Ok(())
}
