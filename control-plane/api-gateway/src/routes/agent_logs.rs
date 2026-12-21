use axum::{
    extract::State,
    http::{header::RETRY_AFTER, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
    Json, Router,
};
use chrono::{DateTime, TimeZone, Utc};
use entity::entities::logs;
use sea_orm::{ActiveValue::Set, DbConn, EntityTrait};
use serde::Deserialize;
use serde_json::json;
use std::sync::OnceLock;
use tokio::sync::Semaphore;
use uuid::Uuid;

use crate::{auth::agent::AgentApiKey, AppState};

const MAX_ENTRIES: usize = 200;
const MAX_MESSAGE_CHARS: usize = 4000;
const MAX_OCCURRENCES: u64 = 1_000_000;
const RETRY_AFTER_SECONDS: &str = "5";
const AGENT_SERVICE: &str = "agent";

static INGEST_PERMITS: OnceLock<Semaphore> = OnceLock::new();

fn default_occurrences() -> u64 {
    1
}

#[derive(Debug, Deserialize)]
pub struct AgentLogEntry {
    pub level: String,
    pub unit: String,
    pub message: String,
    pub timestamp_micros: Option<i64>,
    #[serde(default = "default_occurrences")]
    pub occurrences: u64,
}

#[derive(Debug, Deserialize)]
pub struct AgentLogBatch {
    pub entries: Vec<AgentLogEntry>,
}

fn normalized_level(level: &str) -> &'static str {
    match level {
        "ERROR" => "ERROR",
        _ => "WARN",
    }
}

fn entry_time(entry: &AgentLogEntry) -> DateTime<Utc> {
    entry
        .timestamp_micros
        .and_then(|micros| Utc.timestamp_micros(micros).single())
        .unwrap_or_else(Utc::now)
}

fn overloaded() -> Response {
    (
        StatusCode::TOO_MANY_REQUESTS,
        [(RETRY_AFTER, RETRY_AFTER_SECONDS)],
    )
        .into_response()
}

fn ingest_permits(db: &DbConn) -> &'static Semaphore {
    INGEST_PERMITS.get_or_init(|| {
        let pool = db.get_postgres_connection_pool();
        Semaphore::new(pool.options().get_max_connections() as usize)
    })
}

fn to_model(agent_id: Uuid, entry: AgentLogEntry) -> logs::ActiveModel {
    let at = entry_time(&entry);
    let last_seen = if entry.occurrences > 1 {
        Utc::now()
    } else {
        at
    };
    logs::ActiveModel {
        id: Set(Uuid::new_v4()),
        service: Set(AGENT_SERVICE.to_string()),
        level: Set(normalized_level(&entry.level).to_string()),
        classification: Set("system".to_string()),
        message: Set(entry.message.chars().take(MAX_MESSAGE_CHARS).collect()),
        agent_id: Set(Some(agent_id)),
        workload_id: Set(None),
        organization_id: Set(None),
        created_at: Set(at.into()),
        kind: Set("system".to_string()),
        actor_user_id: Set(None),
        action: Set(None),
        target_type: Set(None),
        target_id: Set(None),
        fields: Set(json!({ "unit": entry.unit })),
        occurrences: Set(i32::try_from(entry.occurrences.clamp(1, MAX_OCCURRENCES)).unwrap_or(1)),
        last_seen_at: Set(last_seen.into()),
    }
}

pub async fn receive_agent_logs(
    agent: AgentApiKey,
    State(state): State<AppState>,
    Json(batch): Json<AgentLogBatch>,
) -> Result<StatusCode, Response> {
    if batch.entries.is_empty() {
        return Ok(StatusCode::NO_CONTENT);
    }
    if batch.entries.len() > MAX_ENTRIES {
        return Err(StatusCode::PAYLOAD_TOO_LARGE.into_response());
    }
    let Ok(_permit) = ingest_permits(&state.agent_log_db).try_acquire() else {
        return Err(overloaded());
    };

    let models: Vec<logs::ActiveModel> = batch
        .entries
        .into_iter()
        .map(|entry| to_model(agent.agent_id, entry))
        .collect();

    logs::Entity::insert_many(models)
        .exec(&state.agent_log_db)
        .await
        .map_err(|error| {
            tracing::error!(error = %error, agent_id = %agent.agent_id, "failed to store agent logs");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        })?;

    Ok(StatusCode::NO_CONTENT)
}

pub fn agent_logs_routes() -> Router<AppState> {
    Router::new().route("/agents/self/logs", post(receive_agent_logs))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overload_answers_429_with_retry_after() {
        let response = overloaded();
        assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(response.headers()[RETRY_AFTER], RETRY_AFTER_SECONDS);
    }

    #[test]
    fn occurrences_are_clamped_into_the_column_range() {
        let model = |occurrences| {
            to_model(
                Uuid::new_v4(),
                AgentLogEntry {
                    level: "WARN".to_string(),
                    unit: "u".to_string(),
                    message: "m".to_string(),
                    timestamp_micros: None,
                    occurrences,
                },
            )
            .occurrences
            .unwrap()
        };
        assert_eq!(model(0), 1);
        assert_eq!(model(7), 7);
        assert_eq!(model(u64::MAX), MAX_OCCURRENCES as i32);
    }
}
