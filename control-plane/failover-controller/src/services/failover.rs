use anyhow::{bail, Context, Result};
use chrono::Utc;
use entity::entities::workloads;
use reqwest::Client;
use sea_orm::DatabaseConnection;
use shared::internal_auth::SignedRequest;
use uuid::Uuid;

use super::eviction::has_volumes;

pub struct FailoverService {
    db: DatabaseConnection,
    http: Client,
    scheduler_url: String,
    volume_manager_url: String,
}

impl FailoverService {
    pub fn new(db: DatabaseConnection) -> Self {
        let scheduler_url = std::env::var("SCHEDULER_SERVICE_URL")
            .unwrap_or_else(|_| "http://localhost:8002".to_string());
        let volume_manager_url = std::env::var("VOLUME_MANAGER_URL")
            .unwrap_or_else(|_| "http://localhost:8003".to_string());

        Self {
            db,
            http: shared::http::client(shared::http::DEFAULT_TIMEOUT),
            scheduler_url,
            volume_manager_url,
        }
    }

    pub async fn handle_failover(
        &self,
        agent_id: Uuid,
        is_leader: impl Fn() -> bool,
    ) -> Result<()> {
        let started_at = Utc::now();

        crate::log_info!(
            "failover",
            &format!("Failover sequence started agent_id={}", agent_id)
        );

        let (with_volumes, without_volumes): (Vec<_>, Vec<_>) = self
            .get_agent_workloads(agent_id)
            .await?
            .into_iter()
            .partition(has_volumes);
        let with_volumes = ids_of(&with_volumes);
        let without_volumes = ids_of(&without_volumes);

        if !without_volumes.is_empty() {
            ensure_leader(&is_leader, agent_id)?;
            self.reschedule_workloads(agent_id, &without_volumes)
                .await?;
        }
        ensure_leader(&is_leader, agent_id)?;
        self.force_detach_volumes(agent_id).await?;
        if !with_volumes.is_empty() {
            ensure_leader(&is_leader, agent_id)?;
            self.reschedule_workloads(agent_id, &with_volumes).await?;
        }
        let workload_ids = [without_volumes, with_volumes].concat();

        let duration_ms = (Utc::now() - started_at).num_milliseconds();

        crate::db::events::insert(
            &self.db,
            Some(agent_id),
            "failover_complete",
            Some(workload_ids.clone()),
            Some(duration_ms),
        )
        .await?;

        crate::log_info!(
            "failover",
            &format!(
                "Failover complete agent_id={} workloads={} duration_ms={}",
                agent_id,
                workload_ids.len(),
                duration_ms
            )
        );

        Ok(())
    }

    async fn get_agent_workloads(&self, agent_id: Uuid) -> Result<Vec<workloads::Model>> {
        use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};

        Ok(workloads::Entity::find()
            .filter(workloads::Column::AssignedAgentId.eq(agent_id))
            .filter(workloads::Column::Status.is_in(shared::workload_status::ACTIVE_STATUSES))
            .all(&self.db)
            .await?)
    }

    async fn force_detach_volumes(&self, agent_id: Uuid) -> Result<()> {
        let url = format!(
            "{}/internal/agents/{}/detach-all",
            self.volume_manager_url, agent_id
        );

        let resp = self
            .http
            .post(&url)
            .signed("volume-manager")
            .send()
            .await
            .with_context(|| format!("volume detach request failed agent_id={}", agent_id))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            anyhow::bail!(
                "volume detach request returned error agent_id={} status={} body={}",
                agent_id,
                status,
                body
            );
        }

        crate::log_info!(
            "failover",
            &format!("Volume detach request succeeded agent_id={}", agent_id)
        );

        Ok(())
    }

    async fn reschedule_workloads(&self, agent_id: Uuid, workload_ids: &[Uuid]) -> Result<()> {
        let url = format!(
            "{}/internal/agents/{}/reschedule",
            self.scheduler_url, agent_id
        );

        let body = serde_json::json!({ "workload_ids": workload_ids });

        let resp = self
            .http
            .post(&url)
            .signed("scheduler")
            .json(&body)
            .send()
            .await
            .with_context(|| format!("reschedule request failed agent_id={}", agent_id))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            anyhow::bail!(
                "reschedule request returned error agent_id={} status={} body={}",
                agent_id,
                status,
                body
            );
        }

        crate::log_info!(
            "failover",
            &format!(
                "Reschedule request succeeded agent_id={} count={}",
                agent_id,
                workload_ids.len()
            )
        );

        Ok(())
    }
}

fn ids_of(workloads: &[workloads::Model]) -> Vec<Uuid> {
    workloads.iter().map(|workload| workload.id).collect()
}

fn ensure_leader(is_leader: &impl Fn() -> bool, agent_id: Uuid) -> Result<()> {
    if !is_leader() {
        bail!("leadership lost during failover agent_id={}", agent_id);
    }
    Ok(())
}
