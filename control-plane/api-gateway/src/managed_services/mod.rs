pub mod children;
pub mod quota;

use chrono::{Duration as ChronoDuration, Utc};
use entity::{
    entities::{managed_services, resource_groups, services},
    ManagedServices, ResourceGroups, Services, Vaults,
};
use sea_orm::{
    sea_query::Expr, ActiveValue::Set, ColumnTrait, ConnectionTrait, DbBackend, DbErr, EntityTrait,
    QueryFilter, Statement,
};
use shared::leader::LeaderLease;
use shared::managed_service_status as status;
use std::time::Duration;
use tokio::time::{interval, sleep};
use uuid::Uuid;

use crate::resource_group_teardown::{remove_contained, Owner};
use crate::{databases, kubernetes, vault_service, AppState};

const LEADER_KEY: &str = "/csfx/leaders/managed-services";
const RECONCILE_INTERVAL: Duration = Duration::from_secs(5);
const CONNECT_RETRY: Duration = Duration::from_secs(10);
const LOCK_SECONDS: i64 = 120;
const BATCH: i64 = 20;
const PROGRESS_DELAY_SECONDS: i64 = 10;
const STEADY_DELAY_SECONDS: i64 = 60;
const MAX_BACKOFF_SECONDS: i64 = 600;

const CLAIM: &str = "UPDATE managed_services SET locked_until = $1, lock_owner = $2
     WHERE id IN (
         SELECT id FROM managed_services
         WHERE (next_reconcile_at IS NULL OR next_reconcile_at <= $3)
           AND (locked_until IS NULL OR locked_until < $3)
           AND (status = 'deleting' OR resource_group_id IN (
               SELECT id FROM resource_groups WHERE status = 'active'))
         ORDER BY next_reconcile_at NULLS FIRST
         LIMIT $4
         FOR UPDATE SKIP LOCKED
     )
     RETURNING *";

pub struct Outcome {
    pub status: &'static str,
    pub reason: Option<String>,
}

pub struct Progress {
    pub ready: usize,
    pub desired: usize,
    pub failed: usize,
    pub surplus: usize,
}

pub fn outcome(previous: &str, progress: &Progress) -> Outcome {
    let complete = progress.ready == progress.desired && progress.surplus == 0;
    let settled = [status::RUNNING, status::DEGRADED, status::UPDATING].contains(&previous);
    let state = match (complete, progress.failed > 0, settled) {
        (true, _, _) => status::RUNNING,
        (false, true, _) => status::DEGRADED,
        (false, false, true) => status::UPDATING,
        (false, false, false) => status::PROVISIONING,
    };
    Outcome {
        status: state,
        reason: (!complete)
            .then(|| format!("{}/{} nodes running", progress.ready, progress.desired)),
    }
}

pub fn backoff_seconds(attempts: i32) -> i64 {
    let exponent = attempts.clamp(0, 6) as u32;
    (PROGRESS_DELAY_SECONDS << exponent).min(MAX_BACKOFF_SECONDS)
}

pub async fn claim_due(
    db: &impl ConnectionTrait,
    owner: Uuid,
) -> Result<Vec<managed_services::Model>, DbErr> {
    let now = Utc::now().naive_utc();
    let until = now + ChronoDuration::seconds(LOCK_SECONDS);
    ManagedServices::find()
        .from_raw_sql(Statement::from_sql_and_values(
            DbBackend::Postgres,
            CLAIM,
            [until.into(), owner.into(), now.into(), BATCH.into()],
        ))
        .all(db)
        .await
}

async fn teardown(state: &AppState, service: &managed_services::Model) -> anyhow::Result<()> {
    let owner = Owner::ManagedService {
        id: service.id,
        resource_group_id: service.resource_group_id,
    };
    remove_contained(state, owner).await?;
    Services::delete_many()
        .filter(services::Column::ManagedServiceId.eq(service.id))
        .exec(&state.db_conn)
        .await?;
    if let Some(vault) = Vaults::find_by_id(service.id).one(&state.db_conn).await? {
        vault_service::destroy_vault(state, &vault).await?;
    }
    ManagedServices::delete_by_id(service.id)
        .exec(&state.db_conn)
        .await?;
    Ok(())
}

async fn group_of(
    state: &AppState,
    service: &managed_services::Model,
) -> anyhow::Result<resource_groups::Model> {
    ResourceGroups::find_by_id(service.resource_group_id)
        .filter(resource_groups::Column::Status.eq("active"))
        .one(&state.db_conn)
        .await?
        .ok_or_else(|| anyhow::anyhow!("resource group is not active"))
}

async fn drive(state: &AppState, service: &managed_services::Model) -> anyhow::Result<Outcome> {
    let group = group_of(state, service).await?;
    match service.kind.as_str() {
        kubernetes::KIND => kubernetes::reconcile::run(state, &group, service).await,
        databases::KIND => databases::reconcile::run(state, &group, service).await,
        other => anyhow::bail!("unknown managed service kind {other}"),
    }
}

async fn finish(
    state: &AppState,
    service: managed_services::Model,
    result: anyhow::Result<Outcome>,
) -> Result<(), DbErr> {
    let now = Utc::now().naive_utc();
    let attempts = service.attempts;
    let terminal = [status::DELETING, status::ARCHIVED].contains(&service.status.as_str());
    let (id, version, owner) = (service.id, service.version, service.lock_owner);
    let mut active = <managed_services::ActiveModel as sea_orm::ActiveModelTrait>::default();
    active.locked_until = Set(None);
    active.lock_owner = Set(None);
    active.updated_at = Set(Some(now));
    let delay = match result {
        Ok(outcome) => {
            let steady = [status::RUNNING, status::ARCHIVED].contains(&outcome.status);
            active.status = Set(outcome.status.to_string());
            active.status_reason = Set(outcome.reason);
            active.attempts = Set(0);
            if steady {
                STEADY_DELAY_SECONDS
            } else {
                PROGRESS_DELAY_SECONDS
            }
        }
        Err(error) => {
            tracing::warn!(error = %error, "managed service reconcile failed");
            active.status_reason = Set(Some(error.to_string()));
            active.attempts = Set(attempts.saturating_add(1));
            if !terminal {
                active.status = Set(status::DEGRADED.to_string());
            }
            backoff_seconds(attempts)
        }
    };
    active.next_reconcile_at = Set(Some(now + ChronoDuration::seconds(delay)));
    let stored = ManagedServices::update_many()
        .set(active)
        .filter(managed_services::Column::Id.eq(id))
        .filter(managed_services::Column::Version.eq(version))
        .filter(managed_services::Column::LockOwner.eq(owner))
        .exec(&state.db_conn)
        .await?;
    if stored.rows_affected == 0 {
        release(state, id, owner).await?;
    }
    Ok(())
}

async fn release(state: &AppState, id: Uuid, owner: Option<Uuid>) -> Result<(), DbErr> {
    ManagedServices::update_many()
        .col_expr(
            managed_services::Column::LockedUntil,
            Expr::value(Option::<chrono::NaiveDateTime>::None),
        )
        .filter(managed_services::Column::Id.eq(id))
        .filter(managed_services::Column::LockOwner.eq(owner))
        .exec(&state.db_conn)
        .await?;
    Ok(())
}

async fn reconcile_one(state: &AppState, service: managed_services::Model) -> Result<(), DbErr> {
    if service.status != status::DELETING {
        let result = drive(state, &service).await;
        return finish(state, service, result).await;
    }
    match teardown(state, &service).await {
        Ok(()) => {
            tracing::info!(managed_service_id = %service.id, "managed service deleted");
            Ok(())
        }
        Err(error) => finish(state, service, Err(error)).await,
    }
}

pub async fn reconcile_once(state: &AppState, owner: Uuid) -> Result<(), DbErr> {
    for service in claim_due(&state.db_conn, owner).await? {
        let id = service.id;
        if let Err(error) = reconcile_one(state, service).await {
            tracing::error!(managed_service_id = %id, error = %error, "managed service not stored");
        }
    }
    Ok(())
}

async fn connect_with_retry() -> LeaderLease {
    loop {
        match LeaderLease::connect(LEADER_KEY).await {
            Ok(leader) => return leader,
            Err(error) => {
                tracing::warn!(error = %error, "managed service reconciler waiting for etcd");
                sleep(CONNECT_RETRY).await;
            }
        }
    }
}

async fn run(state: AppState) {
    let leader = connect_with_retry().await;
    let owner = Uuid::new_v4();
    let mut tick = interval(RECONCILE_INTERVAL);
    loop {
        tick.tick().await;
        if !leader.is_leader() {
            continue;
        }
        if let Err(error) = reconcile_once(&state, owner).await {
            tracing::error!(error = %error, "managed service reconciliation failed");
        }
    }
}

pub fn spawn(state: AppState) {
    tokio::spawn(run(state));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_doubles_and_is_capped() {
        assert_eq!(backoff_seconds(0), 10);
        assert_eq!(backoff_seconds(1), 20);
        assert_eq!(backoff_seconds(50), 600);
    }

    #[test]
    fn status_follows_node_readiness_and_history() {
        let nodes = |ready, desired, failed| Progress {
            ready,
            desired,
            failed,
            surplus: 0,
        };
        assert_eq!(
            outcome("provisioning", &nodes(0, 3, 0)).status,
            "provisioning"
        );
        assert_eq!(outcome("provisioning", &nodes(3, 3, 0)).status, "running");
        assert_eq!(outcome("running", &nodes(2, 3, 0)).status, "updating");
        assert_eq!(outcome("running", &nodes(2, 3, 1)).status, "degraded");
    }
}
