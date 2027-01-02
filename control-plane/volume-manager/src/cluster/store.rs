use chrono::{NaiveDateTime, Utc};
use csfx_agent_api::ceph::{FreeDisk, OsdBacking, StorageReport};
use entity::entities::{agents, ceph_cluster, ceph_nodes};
use sea_orm::sea_query::OnConflict;
use sea_orm::{ActiveValue::Set, ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter};
use shared::bootstrap_tokens::ROLE_MASTER;
use std::collections::HashMap;
use uuid::Uuid;

use super::planner::NodeView;
use crate::db::agents::STATUS_ONLINE;

pub const PHASE_INACTIVE: &str = "inactive";
pub const PHASE_BOOTSTRAPPING: &str = "bootstrapping";
pub const PHASE_ACTIVE: &str = "active";

const REPORT_MAX_AGE: chrono::Duration = chrono::Duration::minutes(5);

pub async fn cluster(db: &impl ConnectionTrait) -> Result<ceph_cluster::Model, DbErr> {
    Ok(ceph_cluster::Entity::find_by_id(true)
        .one(db)
        .await?
        .unwrap_or(ceph_cluster::Model {
            id: true,
            phase: PHASE_INACTIVE.to_string(),
            fsid: None,
            pool_ready: false,
            updated_at: None,
        }))
}

pub async fn set_phase(
    db: &impl ConnectionTrait,
    phase: &str,
    fsid: Option<String>,
) -> Result<(), DbErr> {
    let row = ceph_cluster::ActiveModel {
        id: Set(true),
        phase: Set(phase.to_string()),
        fsid: Set(fsid),
        pool_ready: Set(phase == PHASE_ACTIVE),
        updated_at: Set(Some(Utc::now().naive_utc())),
    };
    ceph_cluster::Entity::insert(row)
        .on_conflict(
            OnConflict::column(ceph_cluster::Column::Id)
                .update_columns([
                    ceph_cluster::Column::Phase,
                    ceph_cluster::Column::Fsid,
                    ceph_cluster::Column::PoolReady,
                    ceph_cluster::Column::UpdatedAt,
                ])
                .to_owned(),
        )
        .exec(db)
        .await
        .map(drop)
}

pub async fn record_report(
    db: &impl ConnectionTrait,
    agent_id: Uuid,
    report: &StorageReport,
) -> Result<(), DbErr> {
    let free_disks = serde_json::to_value(&report.free_disks)
        .map_err(|e| DbErr::Custom(format!("invalid free disks: {e}")))?;
    let row = ceph_nodes::ActiveModel {
        agent_id: Set(agent_id),
        free_disks: Set(free_disks),
        data_free_bytes: Set(clamp(report.data_free_bytes)),
        has_cluster_secrets: Set(report.has_cluster_secrets),
        reported_at: Set(Utc::now().naive_utc()),
        ..Default::default()
    };
    ceph_nodes::Entity::insert(row)
        .on_conflict(
            OnConflict::column(ceph_nodes::Column::AgentId)
                .update_columns([
                    ceph_nodes::Column::FreeDisks,
                    ceph_nodes::Column::DataFreeBytes,
                    ceph_nodes::Column::HasClusterSecrets,
                    ceph_nodes::Column::ReportedAt,
                ])
                .to_owned(),
        )
        .exec(db)
        .await
        .map(drop)
}

pub async fn nodes(db: &impl ConnectionTrait) -> Result<Vec<ceph_nodes::Model>, DbErr> {
    ceph_nodes::Entity::find().all(db).await
}

pub async fn tunnel_ips(db: &impl ConnectionTrait) -> Result<HashMap<Uuid, String>, DbErr> {
    Ok(agents::Entity::find()
        .filter(agents::Column::WgTunnelIp.is_not_null())
        .all(db)
        .await?
        .into_iter()
        .filter_map(|agent| Some((agent.id, agent.wg_tunnel_ip?)))
        .collect())
}

pub async fn node_views(db: &impl ConnectionTrait) -> Result<Vec<NodeView>, DbErr> {
    let agents: HashMap<Uuid, agents::Model> = agents::Entity::find()
        .all(db)
        .await?
        .into_iter()
        .map(|agent| (agent.id, agent))
        .collect();
    let now = Utc::now().naive_utc();
    Ok(nodes(db)
        .await?
        .into_iter()
        .filter_map(|node| Some(node_view(&node, agents.get(&node.agent_id)?, now)))
        .collect())
}

fn node_view(node: &ceph_nodes::Model, agent: &agents::Model, now: NaiveDateTime) -> NodeView {
    NodeView {
        agent_id: node.agent_id,
        zone: agent.zone.clone(),
        master: agent.role == ROLE_MASTER,
        online: agent.status == STATUS_ONLINE,
        fresh: now - node.reported_at <= REPORT_MAX_AGE,
        tunnel_ip: agent.wg_tunnel_ip.clone(),
        free_disks: serde_json::from_value::<Vec<FreeDisk>>(node.free_disks.clone())
            .unwrap_or_default(),
        data_free_bytes: node.data_free_bytes.max(0) as u64,
        has_cluster_secrets: node.has_cluster_secrets,
        mon: node.mon,
        osd_id: node.osd_id.map(|id| id.max(0) as u32),
        osd_file_bytes: node.osd_file_bytes.map(|bytes| bytes.max(0) as u64),
        osd_out: node.osd_out,
    }
}

pub async fn assign_mons(db: &impl ConnectionTrait, agent_ids: &[Uuid]) -> Result<(), DbErr> {
    if agent_ids.is_empty() {
        return Ok(());
    }
    ceph_nodes::Entity::update_many()
        .col_expr(ceph_nodes::Column::Mon, true.into())
        .col_expr(ceph_nodes::Column::UpdatedAt, Utc::now().naive_utc().into())
        .filter(ceph_nodes::Column::AgentId.is_in(agent_ids.to_vec()))
        .exec(db)
        .await
        .map(drop)
}

pub async fn retire_mon(db: &impl ConnectionTrait, agent_id: Uuid) -> Result<(), DbErr> {
    let change = ceph_nodes::ActiveModel {
        mon: Set(false),
        ..Default::default()
    };
    update(db, agent_id, change).await
}

pub async fn assign_osd(
    db: &impl ConnectionTrait,
    agent_id: Uuid,
    osd_id: u32,
    osd_uuid: Uuid,
    key: &str,
    backing: &OsdBacking,
) -> Result<(), DbErr> {
    let (device, file_bytes) = match backing {
        OsdBacking::Device { path } => (Some(path.clone()), None),
        OsdBacking::File { size_bytes } => (None, Some(clamp(*size_bytes))),
    };
    update(
        db,
        agent_id,
        ceph_nodes::ActiveModel {
            osd_id: Set(Some(osd_id as i32)),
            osd_uuid: Set(Some(osd_uuid)),
            osd_key: Set(Some(key.to_string())),
            osd_device: Set(device),
            osd_file_bytes: Set(file_bytes),
            osd_out: Set(false),
            ..Default::default()
        },
    )
    .await
}

pub async fn set_osd_out(
    db: &impl ConnectionTrait,
    agent_id: Uuid,
    out: bool,
) -> Result<(), DbErr> {
    let change = ceph_nodes::ActiveModel {
        osd_out: Set(out),
        ..Default::default()
    };
    update(db, agent_id, change).await
}

pub async fn set_osd_file_bytes(
    db: &impl ConnectionTrait,
    agent_id: Uuid,
    bytes: u64,
) -> Result<(), DbErr> {
    let change = ceph_nodes::ActiveModel {
        osd_file_bytes: Set(Some(clamp(bytes))),
        ..Default::default()
    };
    update(db, agent_id, change).await
}

pub async fn clear_osd(db: &impl ConnectionTrait, agent_id: Uuid) -> Result<(), DbErr> {
    let change = ceph_nodes::ActiveModel {
        osd_id: Set(None),
        osd_uuid: Set(None),
        osd_key: Set(None),
        osd_device: Set(None),
        osd_file_bytes: Set(None),
        osd_out: Set(false),
        ..Default::default()
    };
    update(db, agent_id, change).await
}

async fn update(
    db: &impl ConnectionTrait,
    agent_id: Uuid,
    mut change: ceph_nodes::ActiveModel,
) -> Result<(), DbErr> {
    change.updated_at = Set(Some(Utc::now().naive_utc()));
    ceph_nodes::Entity::update_many()
        .set(change)
        .filter(ceph_nodes::Column::AgentId.eq(agent_id))
        .exec(db)
        .await
        .map(drop)
}

fn clamp(bytes: u64) -> i64 {
    i64::try_from(bytes).unwrap_or(i64::MAX)
}
