use chrono::{DateTime, FixedOffset};
use entity::entities::workloads;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};

use crate::routes::agent_proxy::{agent_call, agent_url, fetch_proxy_ticket, resolve_agent_target};
use crate::AppState;

const RUNNING: &str = "running";
const HEALTHY_STATES: [&str; 2] = [RUNNING, "streaming"];

#[derive(Debug, thiserror::Error)]
pub enum GuestError {
    #[error("the database is not reachable yet")]
    Unreachable,
    #[error("{0}")]
    Rejected(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Member {
    pub name: String,
    pub role: String,
    pub state: String,
    pub timeline: Option<i64>,
    pub lag_bytes: Option<i64>,
    #[serde(default, skip_serializing)]
    pub certificate: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoadCounters {
    pub rows_read: i64,
    pub rows_written: i64,
    pub queries: Option<i64>,
    pub query_ms: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LeaderState {
    pub database_bytes: i64,
    pub last_archived_at: Option<String>,
    pub last_archive_failure_at: Option<String>,
    pub archive_failing: bool,
    pub load: LoadCounters,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Backup {
    pub label: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub started_at: DateTime<FixedOffset>,
    pub finished_at: DateTime<FixedOffset>,
    pub database_bytes: i64,
    pub stored_bytes: i64,
    pub failed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Backups {
    pub enabled: bool,
    pub running: bool,
    pub error: Option<String>,
    pub items: Vec<Backup>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DatabaseStatus {
    pub node: String,
    pub leader: Option<String>,
    pub synchronous: bool,
    pub members: Vec<Member>,
    pub database: Option<LeaderState>,
    pub backups: Option<Backups>,
}

impl DatabaseStatus {
    pub fn healthy_members(&self) -> usize {
        self.members
            .iter()
            .filter(|member| HEALTHY_STATES.contains(&member.state.as_str()))
            .count()
    }
}

#[derive(Deserialize)]
struct Answer<T> {
    ok: Option<T>,
    error: Option<String>,
}

pub async fn call_node<T: DeserializeOwned>(
    state: &AppState,
    node: &workloads::Model,
    command: &str,
    arguments: &Value,
) -> Result<T, GuestError> {
    let unreachable = |_| GuestError::Unreachable;
    let (host, agent_id) = resolve_agent_target(state, node.id)
        .await
        .map_err(unreachable)?;
    let ticket = fetch_proxy_ticket(state, agent_id, &node.id.to_string())
        .await
        .map_err(unreachable)?;
    let url = agent_url("http", &host, &format!("/database/{}/{command}", node.id));
    let response = agent_call(
        reqwest::Method::POST,
        &url,
        ticket,
        node.id,
        "agent refused database command",
        Some(arguments.clone()),
    )
    .await
    .map_err(unreachable)?;
    let answer: Answer<T> = response.json().await.map_err(|error| {
        tracing::warn!(workload_id = %node.id, command = %command, error = %error, "invalid database answer");
        GuestError::Unreachable
    })?;
    match answer {
        Answer {
            ok: Some(value), ..
        } => Ok(value),
        Answer { error, .. } => {
            Err(GuestError::Rejected(error.unwrap_or_else(|| {
                "the database gave no answer".to_string()
            })))
        }
    }
}

fn running(nodes: &[workloads::Model]) -> impl Iterator<Item = &workloads::Model> {
    nodes.iter().filter(|node| node.status == RUNNING)
}

pub async fn status(
    state: &AppState,
    nodes: &[workloads::Model],
) -> Result<DatabaseStatus, GuestError> {
    let mut answer = Err(GuestError::Unreachable);
    for node in running(nodes) {
        answer = call_node::<DatabaseStatus>(state, node, "status", &json!({})).await;
        if answer.as_ref().is_ok_and(|status| status.leader.is_some()) {
            break;
        }
    }
    let seen = answer?;
    let leader = running(nodes).find(|node| seen.leader.as_ref() == Some(&node.name));
    match leader {
        Some(leader) if leader.name != seen.node => {
            call_node(state, leader, "status", &json!({})).await
        }
        _ => Ok(seen),
    }
}

pub async fn on_leader<T: DeserializeOwned>(
    state: &AppState,
    nodes: &[workloads::Model],
    command: &str,
    arguments: &Value,
) -> Result<T, GuestError> {
    let current = status(state, nodes).await?;
    let leader = running(nodes)
        .find(|node| current.leader.as_ref() == Some(&node.name))
        .ok_or(GuestError::Unreachable)?;
    call_node(state, leader, command, arguments).await
}
