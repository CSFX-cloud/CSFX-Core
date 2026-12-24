use std::collections::HashMap;

use anyhow::Result;
use chrono::{DateTime, NaiveDateTime, Utc};
use entity::entities::{failover_events, managed_services};
use sea_orm::sea_query::Expr;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, DatabaseConnection, EntityTrait, QueryFilter,
    QueryOrder, QuerySelect, Set,
};
use uuid::Uuid;

use crate::models::event::FailoverEvent;

pub async fn insert(
    db: &DatabaseConnection,
    agent_id: Option<Uuid>,
    event_type: &str,
    affected_workloads: Option<Vec<Uuid>>,
    duration_ms: Option<i64>,
) -> Result<failover_events::Model> {
    insert_with_severity(
        db,
        agent_id,
        event_type,
        "warning",
        None,
        affected_workloads,
        duration_ms,
    )
    .await
}

pub async fn insert_with_severity(
    db: &DatabaseConnection,
    agent_id: Option<Uuid>,
    event_type: &str,
    severity: &str,
    message: Option<String>,
    affected_workloads: Option<Vec<Uuid>>,
    duration_ms: Option<i64>,
) -> Result<failover_events::Model> {
    let workloads_json =
        affected_workloads.map(|ids| serde_json::to_value(ids).unwrap_or(serde_json::Value::Null));

    let model = failover_events::ActiveModel {
        id: Set(Uuid::new_v4()),
        agent_id: Set(agent_id),
        event_type: Set(event_type.to_string()),
        affected_workloads: Set(workloads_json),
        duration_ms: Set(duration_ms),
        created_at: Set(Utc::now().naive_utc()),
        severity: Set(severity.to_string()),
        status: Set("open".to_string()),
        resolved_at: Set(None),
        message: Set(message),
        managed_service_id: Set(None),
    };
    announce(db, model).await
}

pub async fn insert_for_service(
    db: &DatabaseConnection,
    service: &managed_services::Model,
    event_type: &str,
    message: String,
) -> Result<failover_events::Model> {
    let model = failover_events::ActiveModel {
        id: Set(Uuid::new_v4()),
        event_type: Set(event_type.to_string()),
        created_at: Set(Utc::now().naive_utc()),
        severity: Set("warning".to_string()),
        status: Set("open".to_string()),
        message: Set(Some(message)),
        managed_service_id: Set(Some(service.id)),
        ..Default::default()
    };
    announce(db, model).await
}

async fn announce(
    db: &DatabaseConnection,
    model: failover_events::ActiveModel,
) -> Result<failover_events::Model> {
    let inserted = model.insert(db).await?;

    let db = db.clone();
    let event_type = inserted.event_type.clone();
    let severity = inserted.severity.clone();
    let message = inserted.message.clone();
    tokio::spawn(async move {
        shared::ntfy::notify_event(&db, &event_type, &severity, message.as_deref()).await;
    });

    Ok(inserted)
}

pub async fn find_open(
    db: &DatabaseConnection,
    agent_id: Uuid,
    event_type: &str,
) -> Result<Option<failover_events::Model>> {
    let row = failover_events::Entity::find()
        .filter(failover_events::Column::AgentId.eq(agent_id))
        .filter(failover_events::Column::EventType.eq(event_type))
        .filter(failover_events::Column::Status.eq("open"))
        .order_by_desc(failover_events::Column::CreatedAt)
        .one(db)
        .await?;

    Ok(row)
}

pub type OpenEvents = HashMap<(Uuid, String), failover_events::Model>;

pub async fn open_by_agent(db: &DatabaseConnection) -> Result<OpenEvents> {
    let rows = failover_events::Entity::find()
        .filter(failover_events::Column::AgentId.is_not_null())
        .filter(failover_events::Column::Status.eq("open"))
        .order_by_asc(failover_events::Column::CreatedAt)
        .all(db)
        .await?;

    Ok(rows
        .into_iter()
        .filter_map(|row| Some(((row.agent_id?, row.event_type.clone()), row)))
        .collect())
}

pub async fn open_by_service(
    db: &DatabaseConnection,
) -> Result<HashMap<Uuid, failover_events::Model>> {
    let rows = failover_events::Entity::find()
        .filter(failover_events::Column::ManagedServiceId.is_not_null())
        .filter(failover_events::Column::Status.eq("open"))
        .all(db)
        .await?;

    Ok(rows
        .into_iter()
        .filter_map(|row| Some((row.managed_service_id?, row)))
        .collect())
}

pub async fn resolve(db: &DatabaseConnection, event_id: Uuid) -> Result<()> {
    let event = failover_events::Entity::find_by_id(event_id)
        .one(db)
        .await?
        .ok_or_else(|| anyhow::anyhow!("Event not found event_id={}", event_id))?;

    let mut active: failover_events::ActiveModel = event.into();
    active.status = Set("resolved".to_string());
    active.resolved_at = Set(Some(Utc::now().naive_utc()));
    active.update(db).await?;

    Ok(())
}

pub async fn resolve_many(db: &DatabaseConnection, event_ids: Vec<Uuid>) -> Result<()> {
    failover_events::Entity::update_many()
        .col_expr(failover_events::Column::Status, Expr::value("resolved"))
        .col_expr(
            failover_events::Column::ResolvedAt,
            Expr::value(Utc::now().naive_utc()),
        )
        .filter(failover_events::Column::Id.is_in(event_ids))
        .filter(failover_events::Column::Status.eq("open"))
        .exec(db)
        .await?;

    Ok(())
}

pub struct EventFilter {
    pub status: Option<String>,
    pub agent_id: Option<Uuid>,
    pub after: Option<EventCursor>,
    pub limit: u64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EventCursor {
    created_at: NaiveDateTime,
    id: Uuid,
}

impl EventCursor {
    pub fn of(event: &FailoverEvent) -> Self {
        Self {
            created_at: event.created_at.naive_utc(),
            id: event.id,
        }
    }

    pub fn encode(&self) -> String {
        format!(
            "{}.{}",
            self.created_at.and_utc().timestamp_micros(),
            self.id
        )
    }

    pub fn decode(raw: &str) -> Option<Self> {
        let (micros, id) = raw.split_once('.')?;
        Some(Self {
            created_at: DateTime::from_timestamp_micros(micros.parse().ok()?)?.naive_utc(),
            id: Uuid::parse_str(id).ok()?,
        })
    }
}

pub async fn list(db: &DatabaseConnection, filter: EventFilter) -> Result<Vec<FailoverEvent>> {
    let mut query = failover_events::Entity::find();
    if let Some(status) = filter.status {
        query = query.filter(failover_events::Column::Status.eq(status));
    }
    if let Some(agent_id) = filter.agent_id {
        query = query.filter(failover_events::Column::AgentId.eq(agent_id));
    }
    if let Some(after) = filter.after {
        query = query.filter(
            Condition::any()
                .add(failover_events::Column::CreatedAt.lt(after.created_at))
                .add(
                    Condition::all()
                        .add(failover_events::Column::CreatedAt.eq(after.created_at))
                        .add(failover_events::Column::Id.lt(after.id)),
                ),
        );
    }
    let rows = query
        .order_by_desc(failover_events::Column::CreatedAt)
        .order_by_desc(failover_events::Column::Id)
        .limit(filter.limit)
        .all(db)
        .await?;

    Ok(rows.into_iter().map(into_event).collect())
}

fn into_event(m: failover_events::Model) -> FailoverEvent {
    FailoverEvent {
        id: m.id,
        agent_id: m.agent_id,
        event_type: m.event_type,
        affected_workloads: m
            .affected_workloads
            .and_then(|v| serde_json::from_value(v).ok()),
        duration_ms: m.duration_ms,
        created_at: m.created_at.and_utc(),
        severity: m.severity,
        status: m.status,
        resolved_at: m.resolved_at.map(|t| t.and_utc()),
        message: m.message,
    }
}
