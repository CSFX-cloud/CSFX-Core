use chrono::Utc;
use entity::entities::workloads;
use sea_orm::sea_query::{Expr, Func, SimpleExpr};
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, ConnectionTrait, DatabaseConnection,
    DbBackend, DbErr, EntityTrait, QueryFilter, Statement,
};
use shared::env_secrets::{self, EnvSecretError};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

use crate::models::workload::{
    CreateWorkloadRequest, DesiredState, Named, RestartPolicy, RuntimeClass, UpdateWorkloadRequest,
    VolumeUsage, WorkloadResponse, WorkloadStatus,
};
use crate::services::rightsizing::{recommend_cpu_millicores, recommend_memory_bytes};
use shared::pagination::{keyset_by_id, PageParams};
use shared::qos::QosClass;
use shared::vm::VmConfig;

pub async fn create(
    db: &DatabaseConnection,
    req: &CreateWorkloadRequest,
    guest_ip: Option<String>,
) -> Result<workloads::Model, sea_orm::DbErr> {
    let id = Uuid::new_v4();
    let env_vars = req
        .env_vars
        .as_ref()
        .map(|env| sealed_env(id, env))
        .transpose()?;
    let ports = req
        .ports
        .as_ref()
        .and_then(|p| serde_json::to_value(p).ok());
    let volume_mounts = req
        .volume_mounts
        .as_ref()
        .and_then(|v| serde_json::to_value(v).ok());
    let vm_config = req
        .vm_config
        .as_ref()
        .and_then(|config| serde_json::to_value(config).ok());

    let model = workloads::ActiveModel {
        id: Set(id),
        name: Set(req.name.clone()),
        image: Set(req.image.clone()),
        cpu_millicores: Set(req.cpu_millicores),
        memory_bytes: Set(req.memory_bytes),
        disk_bytes: Set(req.disk_bytes),
        cpu_limit_millicores: Set(req.cpu_limit_millicores),
        memory_limit_bytes: Set(req.memory_limit_bytes),
        spread_key: Set(req.spread_key.clone()),
        topology_spread: Set(req.topology_spread.name().to_string()),
        vm_config: Set(vm_config),
        exclude_masters: Set(req.exclude_masters),
        guest_ip: Set(guest_ip),
        auto_resources: Set(req.auto_resources),
        cpu_usage_peak_percent: Set(None),
        memory_usage_peak_bytes: Set(None),
        env_vars: Set(env_vars),
        ports: Set(ports),
        volume_mounts: Set(volume_mounts),
        status: Set(WorkloadStatus::Pending.name().to_string()),
        assigned_agent_id: Set(None),
        container_id: Set(None),
        created_by: Set(None),
        organization_id: Set(None),
        resource_group_id: Set(req.resource_group_id),
        stack_id: Set(req.stack_id),
        replaces_workload_id: Set(req.replaces),
        service_name: Set(req.service_name.clone()),
        restart_policy: Set(req.restart_policy.name().to_string()),
        max_restarts: Set(req.max_restarts),
        restart_count: Set(0),
        runtime_class: Set(req.runtime_class.name().to_string()),
        desired_state: Set(DesiredState::Running.name().to_string()),
        restart_requested: Set(false),
        cpu_usage_percent: Set(None),
        memory_usage_bytes: Set(None),
        network_rx_bytes: Set(None),
        network_tx_bytes: Set(None),
        volume_usage: Set(None),
        stats_updated_at: Set(None),
        created_at: Set(Utc::now().naive_utc()),
        updated_at: Set(None),
        ..Default::default()
    };

    model.insert(db).await
}

pub async fn used_guest_ips(
    db: &DatabaseConnection,
    resource_group_id: Uuid,
) -> Result<HashSet<String>, sea_orm::DbErr> {
    Ok(workloads::Entity::find()
        .filter(workloads::Column::ResourceGroupId.eq(resource_group_id))
        .all(db)
        .await?
        .into_iter()
        .flat_map(|workload| {
            let extras = workload
                .vm_config
                .and_then(|config| serde_json::from_value::<VmConfig>(config).ok())
                .map(|config| config.extra_ips().cloned().collect::<Vec<_>>())
                .unwrap_or_default();
            workload.guest_ip.into_iter().chain(extras)
        })
        .collect())
}

pub async fn get_without_guest_ip(
    db: &DatabaseConnection,
) -> Result<Vec<workloads::Model>, sea_orm::DbErr> {
    workloads::Entity::find()
        .filter(workloads::Column::ResourceGroupId.is_not_null())
        .filter(workloads::Column::GuestIp.is_null())
        .all(db)
        .await
}

pub async fn set_guest_ip(
    db: &DatabaseConnection,
    workload_id: Uuid,
    guest_ip: String,
) -> Result<(), DbErr> {
    patch(
        db,
        workload_id,
        [(workloads::Column::GuestIp, Expr::value(guest_ip))],
    )
    .await?;
    Ok(())
}

pub async fn assign(
    db: &impl ConnectionTrait,
    workload_id: Uuid,
    agent_id: Uuid,
    expected_agent: Option<Uuid>,
) -> Result<bool, sea_orm::DbErr> {
    move_workload(
        db,
        workload_id,
        expected_agent,
        Some(agent_id),
        WorkloadStatus::Scheduled,
    )
    .await
}

pub async fn unassign(
    db: &impl ConnectionTrait,
    workload_id: Uuid,
    expected_agent: Uuid,
) -> Result<bool, sea_orm::DbErr> {
    move_workload(
        db,
        workload_id,
        Some(expected_agent),
        None,
        WorkloadStatus::Pending,
    )
    .await
}

async fn move_workload(
    db: &impl ConnectionTrait,
    workload_id: Uuid,
    expected_agent: Option<Uuid>,
    target_agent: Option<Uuid>,
    status: WorkloadStatus,
) -> Result<bool, sea_orm::DbErr> {
    let holder = match expected_agent {
        Some(agent_id) => workloads::Column::AssignedAgentId.eq(agent_id),
        None => workloads::Column::AssignedAgentId.is_null(),
    };
    let moved = workloads::Entity::update_many()
        .col_expr(
            workloads::Column::AssignedAgentId,
            Expr::value(target_agent),
        )
        .col_expr(workloads::Column::Status, Expr::value(status.name()))
        .col_expr(
            workloads::Column::UpdatedAt,
            Expr::value(Utc::now().naive_utc()),
        )
        .filter(workloads::Column::Id.eq(workload_id))
        .filter(holder)
        .exec(db)
        .await?;
    Ok(moved.rows_affected == 1)
}

pub async fn update_spec(
    db: &DatabaseConnection,
    workload_id: Uuid,
    req: &UpdateWorkloadRequest,
) -> Result<workloads::Model, DbErr> {
    let workload = require(get_by_id(db, workload_id).await?, workload_id)?;
    let mut active: workloads::ActiveModel = workload.clone().into();

    if let Some(ref image) = req.image {
        active.image = Set(image.clone());
    }
    if let Some(ref env_vars) = req.env_vars {
        let merged = merged_env(workload_id, env_vars, workload.env_vars.as_ref())?;
        active.env_vars = Set(Some(sealed_env(workload_id, &merged)?));
        active.secret_versions = Set(None);
    }
    if let Some(ref ports) = req.ports {
        active.ports = Set(serde_json::to_value(ports).ok());
    }
    if let Some(ref restart_policy) = req.restart_policy {
        active.restart_policy = Set(restart_policy.name().to_string());
    }
    if req.max_restarts.is_some() {
        active.max_restarts = Set(req.max_restarts);
    }
    if let Some(ref volume_mounts) = req.volume_mounts {
        active.volume_mounts = Set(serde_json::to_value(volume_mounts).ok());
    }
    apply_vm_resources(&mut active, req);
    active.generation = Set(workload.generation + 1);

    if req.touches_vm() && workload.desired_state == DesiredState::Stopped.name() {
        return save_spec(db, &workload, active).await;
    }
    request_rollout(db, &workload, active).await
}

fn apply_vm_resources(active: &mut workloads::ActiveModel, req: &UpdateWorkloadRequest) {
    if let Some(cpu_millicores) = req.cpu_millicores {
        active.cpu_millicores = Set(cpu_millicores);
        active.cpu_limit_millicores = Set(None);
    }
    if let Some(memory_bytes) = req.memory_bytes {
        active.memory_bytes = Set(memory_bytes);
        active.memory_limit_bytes = Set(None);
    }
    if let Some(disk_bytes) = req.disk_bytes {
        active.disk_bytes = Set(disk_bytes);
    }
    if let Some(ref vm_config) = req.vm_config {
        active.vm_config = Set(serde_json::to_value(vm_config).ok());
        active.guest_ip = Set(req.guest_ip.clone());
    }
}

pub async fn get_page(
    db: &DatabaseConnection,
    after: Option<Uuid>,
    params: &PageParams,
) -> Result<Vec<WorkloadResponse>, sea_orm::DbErr> {
    let query = workloads::Entity::find();
    let rows = keyset_by_id(query, workloads::Column::Id, after, params)
        .all(db)
        .await?;
    Ok(rows.into_iter().map(into_response).collect())
}

pub async fn get_by_stack_id(
    db: &DatabaseConnection,
    stack_id: Uuid,
) -> Result<Vec<workloads::Model>, sea_orm::DbErr> {
    workloads::Entity::find()
        .filter(workloads::Column::StackId.eq(stack_id))
        .all(db)
        .await
}

pub async fn delete_by_stack_id(
    db: &DatabaseConnection,
    stack_id: Uuid,
) -> Result<(), sea_orm::DbErr> {
    workloads::Entity::delete_many()
        .filter(workloads::Column::StackId.eq(stack_id))
        .exec(db)
        .await?;
    Ok(())
}

pub async fn get_pending(db: &DatabaseConnection) -> Result<Vec<workloads::Model>, sea_orm::DbErr> {
    workloads::Entity::find()
        .filter(workloads::Column::Status.eq(WorkloadStatus::Pending.name()))
        .filter(workloads::Column::AssignedAgentId.is_null())
        .all(db)
        .await
}

pub async fn replacement_for(
    db: &DatabaseConnection,
    workload_id: Uuid,
) -> Result<Option<workloads::Model>, sea_orm::DbErr> {
    workloads::Entity::find()
        .filter(workloads::Column::ReplacesWorkloadId.eq(workload_id))
        .one(db)
        .await
}

pub async fn retiring_due(
    db: &DatabaseConnection,
    now: chrono::NaiveDateTime,
) -> Result<Vec<workloads::Model>, sea_orm::DbErr> {
    workloads::Entity::find()
        .filter(workloads::Column::RetireAfter.lte(now))
        .all(db)
        .await
}

pub async fn replacements(
    db: &DatabaseConnection,
) -> Result<Vec<workloads::Model>, sea_orm::DbErr> {
    workloads::Entity::find()
        .filter(workloads::Column::ReplacesWorkloadId.is_not_null())
        .all(db)
        .await
}

pub async fn get_by_id(
    db: &DatabaseConnection,
    workload_id: Uuid,
) -> Result<Option<workloads::Model>, sea_orm::DbErr> {
    workloads::Entity::find_by_id(workload_id).one(db).await
}

pub async fn assigned_to_agent(
    db: &DatabaseConnection,
    agent_id: Uuid,
    workload_ids: &[Uuid],
) -> Result<HashSet<Uuid>, sea_orm::DbErr> {
    if workload_ids.is_empty() {
        return Ok(HashSet::new());
    }
    Ok(workloads::Entity::find()
        .filter(workloads::Column::Id.is_in(workload_ids.iter().copied()))
        .filter(workloads::Column::AssignedAgentId.eq(agent_id))
        .all(db)
        .await?
        .into_iter()
        .map(|workload| workload.id)
        .collect())
}

pub struct ReportedStatus<'a> {
    pub workload_id: Uuid,
    pub container_id: &'a str,
    pub status: &'a str,
}

pub async fn apply_reported_statuses(
    db: &DatabaseConnection,
    agent_id: Uuid,
    reported: &[ReportedStatus<'_>],
) -> Result<Vec<(Uuid, String)>, DbErr> {
    if reported.is_empty() {
        return Ok(Vec::new());
    }
    let mut values: Vec<sea_orm::Value> = vec![agent_id.into(), Utc::now().naive_utc().into()];
    let rows = reported
        .iter()
        .map(|entry| {
            values.push(entry.workload_id.into());
            values.push(entry.status.into());
            values.push(entry.container_id.into());
            let last = values.len();
            format!(
                "(${}::uuid, ${}::text, ${}::text)",
                last - 2,
                last - 1,
                last
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!(
        "UPDATE workloads AS w SET status = v.status, observed_status = v.status, \
         container_id = COALESCE(NULLIF(v.container_id, ''), w.container_id), updated_at = $2::timestamp \
         FROM (VALUES {rows}) AS v(id, status, container_id) \
         WHERE w.id = v.id AND w.assigned_agent_id = $1 AND (w.status IS DISTINCT FROM v.status \
         OR w.replaces_workload_id IS NOT NULL \
         OR w.observed_status IS DISTINCT FROM v.status \
         OR (v.container_id <> '' AND w.container_id IS DISTINCT FROM v.container_id)) \
         RETURNING w.id, w.status"
    );
    db.query_all(Statement::from_sql_and_values(
        DbBackend::Postgres,
        sql,
        values,
    ))
    .await?
    .iter()
    .map(|row| Ok((row.try_get("", "id")?, row.try_get("", "status")?)))
    .collect()
}

pub async fn set_desired_state(
    db: &DatabaseConnection,
    workload_id: Uuid,
    desired_state: DesiredState,
) -> Result<workloads::Model, DbErr> {
    let mut changes = vec![
        (
            workloads::Column::DesiredState,
            Expr::value(desired_state.name()),
        ),
        (workloads::Column::UpdatedAt, now()),
    ];
    if desired_state == DesiredState::Stopped {
        changes.push((
            workloads::Column::Status,
            Expr::value(WorkloadStatus::Stopped.name()),
        ));
    }
    patch(db, workload_id, changes).await
}

pub async fn request_restart(
    db: &DatabaseConnection,
    workload_id: Uuid,
) -> Result<workloads::Model, DbErr> {
    let workload = require(get_by_id(db, workload_id).await?, workload_id)?;
    let mut active: workloads::ActiveModel = workload.clone().into();
    active.desired_state = Set(DesiredState::Running.name().to_string());

    request_rollout(db, &workload, active).await
}

pub async fn clear_restart_request(
    db: &DatabaseConnection,
    workload_id: Uuid,
) -> Result<(), DbErr> {
    patch(
        db,
        workload_id,
        [
            (workloads::Column::RestartRequested, Expr::value(false)),
            (workloads::Column::UpdatedAt, now()),
        ],
    )
    .await?;
    Ok(())
}

pub async fn update_stats(
    db: &DatabaseConnection,
    workload_id: Uuid,
    cpu_usage_percent: Option<f64>,
    memory_usage_bytes: Option<i64>,
    network_rx_bytes: Option<i64>,
    network_tx_bytes: Option<i64>,
    volume_usage: Option<Vec<VolumeUsage>>,
) -> Result<(), DbErr> {
    let volume_usage = volume_usage.and_then(|usage| serde_json::to_value(usage).ok());
    patch(
        db,
        workload_id,
        [
            (
                workloads::Column::CpuUsagePeakPercent,
                peak_of(workloads::Column::CpuUsagePeakPercent, cpu_usage_percent),
            ),
            (
                workloads::Column::MemoryUsagePeakBytes,
                peak_of(workloads::Column::MemoryUsagePeakBytes, memory_usage_bytes),
            ),
            (
                workloads::Column::CpuUsagePercent,
                Expr::value(cpu_usage_percent),
            ),
            (
                workloads::Column::MemoryUsageBytes,
                Expr::value(memory_usage_bytes),
            ),
            (
                workloads::Column::NetworkRxBytes,
                Expr::value(network_rx_bytes),
            ),
            (
                workloads::Column::NetworkTxBytes,
                Expr::value(network_tx_bytes),
            ),
            (workloads::Column::VolumeUsage, Expr::value(volume_usage)),
            (workloads::Column::StatsUpdatedAt, now()),
        ],
    )
    .await?;
    Ok(())
}

pub async fn delete(db: &DatabaseConnection, workload_id: Uuid) -> Result<(), DbErr> {
    let deleted = workloads::Entity::delete_many()
        .filter(workloads::Column::Id.eq(workload_id))
        .exec(db)
        .await?;
    if deleted.rows_affected == 0 {
        return Err(not_found(workload_id));
    }
    Ok(())
}

fn not_found(workload_id: Uuid) -> DbErr {
    DbErr::RecordNotFound(workload_id.to_string())
}

fn require(
    workload: Option<workloads::Model>,
    workload_id: Uuid,
) -> Result<workloads::Model, DbErr> {
    workload.ok_or_else(|| not_found(workload_id))
}

fn now() -> SimpleExpr {
    Expr::value(Utc::now().naive_utc())
}

fn peak_of(column: workloads::Column, sample: impl Into<sea_orm::Value>) -> SimpleExpr {
    Func::greatest([Expr::col(column).into(), Expr::value(sample)]).into()
}

async fn patch(
    db: &DatabaseConnection,
    workload_id: Uuid,
    changes: impl IntoIterator<Item = (workloads::Column, SimpleExpr)>,
) -> Result<workloads::Model, DbErr> {
    let update = changes.into_iter().fold(
        workloads::Entity::update_many(),
        |update, (column, value)| update.col_expr(column, value),
    );
    update
        .filter(workloads::Column::Id.eq(workload_id))
        .exec_with_returning(db)
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| not_found(workload_id))
}

async fn request_rollout(
    db: &DatabaseConnection,
    workload: &workloads::Model,
    mut active: workloads::ActiveModel,
) -> Result<workloads::Model, DbErr> {
    apply_auto_resources(workload, &mut active);
    active.restart_requested = Set(true);
    active.status = Set(WorkloadStatus::Starting.name().to_string());
    save_spec(db, workload, active).await
}

async fn save_spec(
    db: &DatabaseConnection,
    workload: &workloads::Model,
    mut active: workloads::ActiveModel,
) -> Result<workloads::Model, DbErr> {
    active.updated_at = Set(Some(Utc::now().naive_utc()));

    let applied = workloads::Entity::update_many()
        .set(active)
        .filter(workloads::Column::Id.eq(workload.id))
        .filter(workloads::Column::Generation.eq(workload.generation))
        .exec(db)
        .await?;
    if applied.rows_affected == 0 {
        return Err(DbErr::RecordNotUpdated);
    }
    require(get_by_id(db, workload.id).await?, workload.id)
}

fn apply_auto_resources(workload: &workloads::Model, active: &mut workloads::ActiveModel) {
    if !workload.auto_resources {
        return;
    }
    if let Some(peak) = workload.cpu_usage_peak_percent {
        let ceiling = workload
            .cpu_limit_millicores
            .unwrap_or(workload.cpu_millicores);
        active.cpu_limit_millicores = Set(Some(ceiling));
        active.cpu_millicores = Set(recommend_cpu_millicores(peak).min(ceiling));
    }
    if let Some(peak) = workload.memory_usage_peak_bytes {
        let ceiling = workload.memory_limit_bytes.unwrap_or(workload.memory_bytes);
        active.memory_limit_bytes = Set(Some(ceiling));
        active.memory_bytes = Set(recommend_memory_bytes(peak).min(ceiling));
    }
    active.cpu_usage_peak_percent = Set(None);
    active.memory_usage_peak_bytes = Set(None);
}

fn custom_error(error: EnvSecretError) -> sea_orm::DbErr {
    sea_orm::DbErr::Custom(error.to_string())
}

fn sealed_env(
    id: Uuid,
    env: &HashMap<String, String>,
) -> Result<serde_json::Value, sea_orm::DbErr> {
    env_secrets::seal_map(env, &env_secrets::workload_env(id)).map_err(custom_error)
}

fn masked_env(id: Uuid, stored: Option<&serde_json::Value>) -> Option<HashMap<String, String>> {
    let redacted = env_secrets::redact(stored?, &env_secrets::workload_env(id))?;
    serde_json::from_value(redacted).ok()
}

pub(crate) fn merged_env(
    id: Uuid,
    submitted: &HashMap<String, String>,
    stored: Option<&serde_json::Value>,
) -> Result<HashMap<String, String>, sea_orm::DbErr> {
    if !env_secrets::contains_mask(submitted) {
        return Ok(submitted.clone());
    }
    let current = stored
        .map(|value| env_secrets::open_map(value, &env_secrets::workload_env(id)))
        .transpose()
        .map_err(custom_error)?
        .unwrap_or_default();
    Ok(env_secrets::restore_masked(submitted.clone(), &current))
}

pub fn redacted(mut model: workloads::Model) -> workloads::Model {
    model.env_vars = model
        .env_vars
        .as_ref()
        .and_then(|stored| env_secrets::redact(stored, &env_secrets::workload_env(model.id)));
    model
}

pub async fn seal_legacy_env(db: &DatabaseConnection) -> Result<u64, sea_orm::DbErr> {
    let rows = workloads::Entity::find()
        .filter(Expr::cust("jsonb_typeof(env_vars::jsonb) = 'object'"))
        .all(db)
        .await?;
    let mut sealed = 0;
    for row in rows {
        let Some(stored) = row.env_vars.as_ref() else {
            continue;
        };
        let replacement =
            env_secrets::seal(stored, &env_secrets::workload_env(row.id)).map_err(custom_error)?;
        let applied = workloads::Entity::update_many()
            .col_expr(workloads::Column::EnvVars, Expr::value(replacement))
            .filter(workloads::Column::Id.eq(row.id))
            .filter(workloads::Column::Generation.eq(row.generation))
            .exec(db)
            .await?;
        sealed += applied.rows_affected;
    }
    Ok(sealed)
}

fn into_response(m: workloads::Model) -> WorkloadResponse {
    let env_vars = masked_env(m.id, m.env_vars.as_ref());
    let ports = m
        .ports
        .as_ref()
        .and_then(|p| serde_json::from_value(p.clone()).ok());
    let volume_mounts = m
        .volume_mounts
        .as_ref()
        .and_then(|v| serde_json::from_value(v.clone()).ok());

    WorkloadResponse {
        id: m.id,
        name: m.name,
        image: m.image,
        cpu_millicores: m.cpu_millicores,
        memory_bytes: m.memory_bytes,
        disk_bytes: m.disk_bytes,
        cpu_limit_millicores: m.cpu_limit_millicores,
        memory_limit_bytes: m.memory_limit_bytes,
        qos_class: QosClass::classify(
            m.cpu_millicores,
            m.cpu_limit_millicores,
            m.memory_bytes,
            m.memory_limit_bytes,
        ),
        auto_resources: m.auto_resources,
        guest_ip: m.guest_ip,
        recommended_cpu_millicores: m.cpu_usage_peak_percent.map(recommend_cpu_millicores),
        recommended_memory_bytes: m.memory_usage_peak_bytes.map(recommend_memory_bytes),
        status: WorkloadStatus::from_name(&m.status),
        assigned_agent_id: m.assigned_agent_id,
        container_id: m.container_id,
        env_vars,
        ports,
        volume_mounts,
        resource_group_id: m.resource_group_id,
        stack_id: m.stack_id,
        replaces_workload_id: m.replaces_workload_id,
        retire_after: m.retire_after.map(|time| time.and_utc()),
        rollout_error: m.rollout_error,
        service_name: m.service_name,
        restart_policy: RestartPolicy::from_name(&m.restart_policy),
        max_restarts: m.max_restarts,
        restart_count: m.restart_count,
        runtime_class: RuntimeClass::from_name(&m.runtime_class),
        desired_state: DesiredState::from_name(&m.desired_state),
        vm_config: m
            .vm_config
            .and_then(|config| serde_json::from_value(config).ok()),
        cpu_usage_percent: m.cpu_usage_percent,
        memory_usage_bytes: m.memory_usage_bytes,
        network_rx_bytes: m.network_rx_bytes,
        network_tx_bytes: m.network_tx_bytes,
        volume_usage: m
            .volume_usage
            .and_then(|usage| serde_json::from_value(usage).ok()),
        stats_updated_at: m.stats_updated_at.map(|dt| dt.and_utc()),
        created_at: m.created_at.and_utc(),
        updated_at: m.updated_at.map(|dt| dt.and_utc()),
    }
}
