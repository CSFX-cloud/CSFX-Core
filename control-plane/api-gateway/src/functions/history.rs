use std::time::{Duration, Instant};

use chrono::Utc;
use csfx_agent_api::functions::COLD_START_HEADER;
use entity::entities::{function_invocations, functions};
use reqwest::Response;
use sea_orm::{ActiveModelTrait, DatabaseConnection, EntityTrait, IntoActiveModel};
use tokio::sync::mpsc::{channel, Receiver, Sender};
use uuid::Uuid;

use super::dispatch::{self, log_of, Call, DispatchError};
use crate::AppState;

const QUEUE_CAPACITY: usize = 10_000;
const BATCH_ROWS: usize = 500;
const FLUSH_INTERVAL: Duration = Duration::from_millis(500);
const MAX_PATH_LENGTH: usize = 512;

#[derive(Clone, Copy)]
pub enum Source {
    Http,
    Test,
    Async,
    Schedule,
}

impl Source {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Http => "http",
            Self::Test => "test",
            Self::Async => "async",
            Self::Schedule => "schedule",
        }
    }
}

pub struct Origin<'a> {
    pub source: &'a str,
    pub job_id: Option<Uuid>,
}

impl From<Source> for Origin<'static> {
    fn from(source: Source) -> Self {
        Self {
            source: source.as_str(),
            job_id: None,
        }
    }
}

#[derive(Clone)]
pub struct History(Sender<function_invocations::Model>);

impl History {
    pub fn start(db: DatabaseConnection) -> Self {
        let (sender, receiver) = channel(QUEUE_CAPACITY);
        tokio::spawn(write(db, receiver));
        Self(sender)
    }

    fn record(&self, invocation: function_invocations::Model) {
        if self.0.try_send(invocation).is_err() {
            tracing::warn!("function history is overloaded, an entry was dropped");
        }
    }
}

async fn write(db: DatabaseConnection, mut receiver: Receiver<function_invocations::Model>) {
    let mut batch = Vec::with_capacity(BATCH_ROWS);
    while receiver.recv_many(&mut batch, BATCH_ROWS).await > 0 {
        store(&db, std::mem::take(&mut batch)).await;
        if receiver.is_empty() {
            tokio::time::sleep(FLUSH_INTERVAL).await;
        }
    }
}

async fn store(db: &DatabaseConnection, batch: Vec<function_invocations::Model>) {
    let rows = batch
        .iter()
        .cloned()
        .map(IntoActiveModel::into_active_model);
    let Err(error) = function_invocations::Entity::insert_many(rows)
        .exec_without_returning(db)
        .await
    else {
        return;
    };
    tracing::debug!(error = %error, rows = batch.len(), "storing function history one by one");
    for invocation in batch {
        let function_id = invocation.function_id;
        if let Err(error) = invocation.into_active_model().insert(db).await {
            tracing::warn!(function_id = %function_id, error = %error, "function history entry was not stored");
        }
    }
}

fn stored_path(path_and_query: &str) -> String {
    path_and_query
        .split('?')
        .next()
        .unwrap_or_default()
        .chars()
        .take(MAX_PATH_LENGTH)
        .collect()
}

fn storable(log: &str) -> String {
    log.replace('\0', "")
}

pub async fn invoke(
    state: &AppState,
    function: &functions::Model,
    call: &Call,
    request_id: Uuid,
    origin: Origin<'_>,
) -> Result<Response, DispatchError> {
    let created_at = Utc::now().naive_utc();
    let started = Instant::now();
    let result = dispatch::invoke(state, function, call, request_id).await;
    let (status, error, cold_start, log) = match &result {
        Ok(reply) => (
            reply.status(),
            None,
            reply.headers().contains_key(COLD_START_HEADER),
            log_of(reply.headers()),
        ),
        Err(failure) => (
            failure.status(),
            Some(failure.to_string()),
            false,
            failure.log().to_string(),
        ),
    };
    state.function_history.record(function_invocations::Model {
        id: request_id,
        function_id: function.id,
        version_id: function.current_version_id,
        job_id: origin.job_id,
        source: origin.source.to_string(),
        method: call.method.as_str().chars().take(16).collect(),
        path: stored_path(&call.path_and_query),
        status_code: i32::from(status.as_u16()),
        error,
        cold_start,
        duration_ms: i64::try_from(started.elapsed().as_millis()).unwrap_or(i64::MAX),
        memory_mib: function.memory_mib,
        log: storable(&log),
        created_at,
    });
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_strings_and_null_bytes_are_not_stored() {
        assert_eq!(stored_path("/a/b?token=secret"), "/a/b");
        assert_eq!(stored_path(&"/x".repeat(600)).len(), MAX_PATH_LENGTH);
        assert_eq!(storable("a\0b"), "ab");
    }
}
