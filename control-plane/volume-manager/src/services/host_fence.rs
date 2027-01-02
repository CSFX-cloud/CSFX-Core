use entity::entities::volumes;
use uuid::Uuid;

use super::volume::VolumeService;
use crate::ceph::storage::host_fence;
use crate::db::agents;
use crate::{log_error, log_info, log_warn};

impl VolumeService {
    pub(crate) async fn fence_lost_host(
        &self,
        agent_id: Uuid,
        attached: &[volumes::Model],
    ) -> Result<bool, String> {
        if !attached.iter().any(|v| self.ceph_for(v).is_some()) {
            return Ok(false);
        }
        let Some(address) = agents::lost_host_address(&self.db, agent_id)
            .await
            .map_err(|e| e.to_string())?
        else {
            return Ok(false);
        };
        if let Err(e) = host_fence::fence(&address).await {
            log_warn!(
                "host_fence",
                &format!(
                    "Host fence unavailable, fencing each volume agent_id={} address={} err={:#}",
                    agent_id, address, e
                )
            );
            return Ok(false);
        }
        log_info!(
            "host_fence",
            &format!("Fenced host agent_id={} address={}", agent_id, address)
        );
        Ok(true)
    }

    pub async fn lift_returned_hosts(&self) -> anyhow::Result<()> {
        let fenced = host_fence::fenced().await?;
        if fenced.is_empty() {
            return Ok(());
        }
        for address in agents::online_addresses(&self.db).await? {
            if !fenced.contains(&address) {
                continue;
            }
            match host_fence::lift(&address).await {
                Ok(()) => log_info!(
                    "host_fence",
                    &format!("Lifted host fence address={}", address)
                ),
                Err(e) => log_error!(
                    "host_fence",
                    &format!("Lifting host fence failed address={} err={:#}", address, e)
                ),
            }
        }
        Ok(())
    }
}
