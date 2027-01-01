use chrono::{Duration as ChronoDuration, NaiveDateTime, Utc};
use entity::{
    entities::{managed_services, resource_groups, services, workloads},
    ManagedServices, Services,
};
use sea_orm::{sea_query::Expr, ColumnTrait, EntityTrait, QueryFilter};
use serde_json::{json, Value};
use shared::managed_service_status as status;
use std::time::Duration;
use tokio::time::timeout;

use super::guest::{self, DatabaseStatus, GuestError};
use super::plan::{desired_names, next_steps, progress, ObservedNode, Step};
use super::provision::{ensure_foundation, is_outdated, start_node, Foundation};
use super::server_identity;
use super::spec::{DatabaseSpec, Retirement};
use crate::managed_services::children::{delete_node, delete_volume, load_children, Children};
use crate::managed_services::{outcome, Outcome, Progress};
use crate::AppState;

const GUEST_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_BACKUP_AGE_HOURS: i64 = 26;

fn observe(spec: &DatabaseSpec, image: &str, children: &Children) -> Vec<ObservedNode> {
    children
        .workloads
        .iter()
        .map(|workload| ObservedNode {
            id: workload.id,
            name: workload.name.clone(),
            status: workload.status.clone(),
            outdated: is_outdated(spec, image, workload, children.volumes.get(&workload.name)),
        })
        .collect()
}

async fn guest_status(
    state: &AppState,
    nodes: &[workloads::Model],
) -> Result<DatabaseStatus, GuestError> {
    timeout(GUEST_TIMEOUT, guest::status(state, nodes))
        .await
        .unwrap_or(Err(GuestError::Unreachable))
}

pub fn backup_problem(
    spec: &DatabaseSpec,
    current: &DatabaseStatus,
    created_at: NaiveDateTime,
    now: NaiveDateTime,
) -> Option<String> {
    if spec.backup_retention_days == 0 {
        return None;
    }
    if let Some(error) = current.backups.as_ref().and_then(|b| b.error.as_ref()) {
        return Some(format!("backup failed: {error}"));
    }
    if current.database.as_ref().is_some_and(|d| d.archive_failing) {
        return Some("the write-ahead log cannot be archived".to_string());
    }
    let newest = current
        .backups
        .iter()
        .flat_map(|backups| &backups.items)
        .filter(|backup| !backup.failed)
        .map(|backup| backup.finished_at.naive_utc())
        .max()
        .unwrap_or(created_at);
    (now - newest > ChronoDuration::hours(MAX_BACKUP_AGE_HOURS))
        .then(|| format!("no backup finished within {MAX_BACKUP_AGE_HOURS} hours"))
}

fn live_outcome(
    service: &managed_services::Model,
    spec: &DatabaseSpec,
    current: &DatabaseStatus,
) -> Outcome {
    let healthy = current.healthy_members();
    let expected = usize::from(spec.nodes());
    if current.leader.is_none() || healthy < expected {
        let starting = service.status == status::PROVISIONING;
        return Outcome {
            status: if starting {
                status::PROVISIONING
            } else {
                status::DEGRADED
            },
            reason: Some(format!("{healthy}/{expected} database members healthy")),
        };
    }
    let problem = backup_problem(spec, current, service.created_at, Utc::now().naive_utc());
    Outcome {
        status: match problem {
            Some(_) => status::DEGRADED,
            None => status::RUNNING,
        },
        reason: problem,
    }
}

async fn apply(
    state: &AppState,
    service: &managed_services::Model,
    spec: &DatabaseSpec,
    foundation: &Foundation,
    children: &Children,
    step: Step,
) -> anyhow::Result<()> {
    match step {
        Step::Create(node) => start_node(state, service, spec, foundation, &node, children).await,
        Step::Remove(id) => delete_node(state, id).await,
        Step::Switchover { candidate } => {
            let arguments = json!({ "candidate": candidate });
            guest::on_leader::<Value>(state, &children.workloads, "switchover", &arguments).await?;
            Ok(())
        }
    }
}

async fn remove_surplus_volumes(
    state: &AppState,
    desired: &[String],
    children: &Children,
) -> anyhow::Result<()> {
    for (name, volume) in &children.volumes {
        let in_use = children.workloads.iter().any(|node| node.name == *name);
        if !in_use && !desired.contains(name) {
            delete_volume(state, volume.id).await?;
        }
    }
    Ok(())
}

async fn expire(state: &AppState, service: &managed_services::Model) -> anyhow::Result<()> {
    ManagedServices::update_many()
        .col_expr(
            managed_services::Column::Status,
            Expr::value(status::DELETING),
        )
        .col_expr(
            managed_services::Column::Version,
            Expr::value(service.version.saturating_add(1)),
        )
        .filter(managed_services::Column::Id.eq(service.id))
        .exec(&state.db_conn)
        .await?;
    Ok(())
}

async fn final_backup_done(
    state: &AppState,
    children: &Children,
    retirement: &Retirement,
) -> anyhow::Result<bool> {
    let current = guest_status(state, &children.workloads).await?;
    let Some(backups) = current.backups else {
        anyhow::bail!("the database has no leader for the final backup");
    };
    let done = backups
        .items
        .iter()
        .any(|item| !item.failed && item.started_at.naive_utc() >= retirement.requested_at);
    if !done && !backups.running {
        guest::on_leader::<Value>(state, &children.workloads, "backup", &json!({})).await?;
    }
    Ok(done)
}

async fn retire(
    state: &AppState,
    service: &managed_services::Model,
    retirement: &Retirement,
) -> anyhow::Result<Outcome> {
    let children = load_children(state, service.id).await?;
    if service.status != status::ARCHIVED {
        let done = final_backup_done(state, &children, retirement).await?;
        return Ok(Outcome {
            status: if done {
                status::ARCHIVED
            } else {
                status::UPDATING
            },
            reason: Some("taking the final backup".to_string()),
        });
    }
    for node in &children.workloads {
        delete_node(state, node.id).await?;
    }
    for volume in children.volumes.values() {
        delete_volume(state, volume.id).await?;
    }
    Services::delete_many()
        .filter(services::Column::ManagedServiceId.eq(service.id))
        .exec(&state.db_conn)
        .await?;
    if Utc::now().naive_utc() >= retirement.keep_until {
        expire(state, service).await?;
    }
    Ok(Outcome {
        status: status::ARCHIVED,
        reason: Some(format!(
            "backups are kept until {}",
            retirement.keep_until.format("%Y-%m-%d")
        )),
    })
}

fn unanswered(previous: &str) -> Outcome {
    Outcome {
        status: match previous {
            status::PROVISIONING => status::PROVISIONING,
            _ => status::DEGRADED,
        },
        reason: Some("waiting for the database to answer".to_string()),
    }
}

fn pending(previous: &str, nodes: &Progress) -> Outcome {
    let next = outcome(previous, nodes);
    match next.status {
        status::RUNNING => Outcome {
            status: status::UPDATING,
            reason: Some("replacing database nodes".to_string()),
        },
        _ => next,
    }
}

async fn sync_settings(
    state: &AppState,
    spec: &DatabaseSpec,
    children: &Children,
    current: &DatabaseStatus,
) -> anyhow::Result<()> {
    if current.leader.is_none() || current.synchronous == spec.synchronous {
        return Ok(());
    }
    let arguments = json!({ "synchronous": spec.synchronous });
    guest::on_leader::<Value>(state, &children.workloads, "configure", &arguments).await?;
    Ok(())
}

pub async fn run(
    state: &AppState,
    group: &resource_groups::Model,
    service: &managed_services::Model,
) -> anyhow::Result<Outcome> {
    let spec: DatabaseSpec = serde_json::from_value(service.spec.clone())?;
    if let Some(retirement) = &spec.retirement {
        return retire(state, service, retirement).await;
    }
    let foundation = ensure_foundation(state, group, service, &spec).await?;
    let children = load_children(state, service.id).await?;
    let desired = desired_names(&service.name, &spec);
    let observed = observe(&spec, &foundation.image, &children);
    let nodes = progress(&desired, &observed);
    let current = match nodes.ready == nodes.desired {
        true => guest_status(state, &children.workloads).await.ok(),
        false => None,
    };
    let healthy_leader = current
        .as_ref()
        .filter(|current| current.healthy_members() == children.workloads.len())
        .and_then(|current| current.leader.as_deref());
    let steps = next_steps(&desired, &observed, healthy_leader);
    let settled = steps.is_empty() && nodes.ready == nodes.desired;
    for step in steps {
        apply(state, service, &spec, &foundation, &children, step).await?;
    }
    remove_surplus_volumes(state, &desired, &children).await?;
    if !settled {
        return Ok(pending(&service.status, &nodes));
    }
    let Some(current) = current else {
        return Ok(unanswered(&service.status));
    };
    sync_settings(state, &spec, &children, &current).await?;
    server_identity::distribute(
        state,
        &foundation.identity,
        &current.members,
        &children.workloads,
    )
    .await;
    Ok(live_outcome(service, &spec, &current))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::databases::spec::tests::spec;

    fn current(backups: Value) -> DatabaseStatus {
        serde_json::from_value(json!({
            "node": "db-0", "leader": "db-0", "synchronous": false, "members": [],
            "database": { "database_bytes": 1, "last_archived_at": null, "last_archive_failure_at": null, "archive_failing": false,
                          "load": { "rows_read": 0, "rows_written": 0, "queries": 0, "query_ms": 0.0 } },
            "backups": { "enabled": true, "running": false, "error": null, "items": backups },
        }))
        .unwrap()
    }

    #[test]
    fn a_stale_backup_is_a_problem_unless_backups_are_off() {
        let now = Utc::now().naive_utc();
        let old = now - ChronoDuration::hours(30);
        let backup = |failed: bool| {
            json!([{ "label": "a", "type": "full", "started_at": now.and_utc(), "finished_at": now.and_utc(),
                     "database_bytes": 1, "stored_bytes": 1, "failed": failed }])
        };
        let check =
            |spec: &DatabaseSpec, items: Value| backup_problem(spec, &current(items), old, now);

        assert!(check(&spec(0), backup(false)).is_none());
        assert!(check(&spec(0), backup(true)).is_some());
        assert!(check(&spec(0), json!([])).is_some());
        let mut without = spec(0);
        without.backup_retention_days = 0;
        assert!(check(&without, json!([])).is_none());
    }
}
