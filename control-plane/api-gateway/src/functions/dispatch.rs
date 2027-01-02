use std::sync::LazyLock;
use std::time::Duration;

use axum::body::Bytes;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode};
use base64::{engine::general_purpose::STANDARD, Engine};
use csfx_agent_api::functions::{
    is_forwardable, ticket_scope, Outcome, WarmRequest, INSTANCES_HEADER, LOG_HEADER,
    MAX_INSTANCES_HEADER, OUTCOME_HEADER, REQUEST_ID_HEADER, START_ALLOWANCE_SECONDS,
};
use entity::entities::functions;
use reqwest::{Client, RequestBuilder, Response};
use sea_orm::DbErr;
use thiserror::Error;
use uuid::Uuid;

use super::{nodes, nodes::Node, spec};
use crate::{
    routes::agent_proxy::{agent_url, fetch_proxy_ticket, PROXY_TICKET_HEADER},
    ttl_cache::TtlCache,
    AppState,
};

pub const MAX_NODES_TRIED: usize = 5;
const NODE_CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
const TRANSFER_ALLOWANCE_SECONDS: u64 = 30;
const TICKET_TTL: Duration = Duration::from_secs(40);

static TICKETS: LazyLock<TtlCache<String>> = LazyLock::new(|| TtlCache::new(TICKET_TTL));
static CLIENT: LazyLock<Client> = LazyLock::new(|| {
    Client::builder()
        .connect_timeout(NODE_CONNECT_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("failed to build function client")
});

#[derive(Debug, Error)]
pub enum DispatchError {
    #[error("the function has no deployed version")]
    NotDeployed,
    #[error("the function reached its instance limit")]
    LimitReached,
    #[error("no node has capacity for the function")]
    NoCapacity,
    #[error("the function failed")]
    Failed(String),
    #[error("the function timed out")]
    TimedOut(String),
    #[error("the node lost the invocation")]
    Interrupted,
    #[error("the function environment is unavailable")]
    Environment(String),
    #[error("internal error")]
    Database(#[from] DbErr),
}

impl DispatchError {
    pub fn status(&self) -> StatusCode {
        match self {
            Self::NotDeployed => StatusCode::NOT_FOUND,
            Self::LimitReached => StatusCode::TOO_MANY_REQUESTS,
            Self::NoCapacity | Self::Environment(_) => StatusCode::SERVICE_UNAVAILABLE,
            Self::Failed(_) | Self::Interrupted => StatusCode::BAD_GATEWAY,
            Self::TimedOut(_) => StatusCode::GATEWAY_TIMEOUT,
            Self::Database(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    pub fn log(&self) -> &str {
        match self {
            Self::Failed(log) | Self::TimedOut(log) => log,
            _ => "",
        }
    }
}

pub struct Call {
    pub method: Method,
    pub path_and_query: String,
    pub headers: HeaderMap,
    pub body: Bytes,
}

enum Reply {
    Completed(Response),
    Full { instances: usize },
    Unreachable,
}

pub fn forwardable(headers: &HeaderMap) -> HeaderMap {
    headers
        .iter()
        .filter(|(name, _)| is_forwardable(name.as_str()))
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect()
}

pub fn log_of(headers: &HeaderMap) -> String {
    headers
        .get(LOG_HEADER)
        .and_then(|value| STANDARD.decode(value).ok())
        .map(|log| String::from_utf8_lossy(&log).into_owned())
        .unwrap_or_default()
}

pub async fn invoke(
    state: &AppState,
    function: &functions::Model,
    call: &Call,
    request_id: Uuid,
) -> Result<Response, DispatchError> {
    let mut headers = forwardable(&call.headers);
    if let Ok(value) = HeaderValue::from_str(&request_id.to_string()) {
        headers.insert(REQUEST_ID_HEADER, value);
    }
    let limit = function.timeout_seconds.unsigned_abs();
    let limit = Duration::from_secs(
        u64::from(limit) + START_ALLOWANCE_SECONDS + TRANSFER_ALLOWANCE_SECONDS,
    );
    let path = format!("/invoke{}", call.path_and_query);
    try_nodes(
        state,
        function,
        function.max_instances,
        |node, remaining| {
            CLIENT
                .request(call.method.clone(), revision_url(node, function, &path))
                .headers(headers.clone())
                .header(MAX_INSTANCES_HEADER, remaining)
                .timeout(limit)
                .body(call.body.clone())
        },
    )
    .await
}

pub async fn warm(state: &AppState, function: &functions::Model) -> Result<(), DispatchError> {
    let limit = Duration::from_secs(START_ALLOWANCE_SECONDS);
    try_nodes(
        state,
        function,
        function.min_instances,
        |node, remaining| {
            CLIENT
                .post(revision_url(node, function, "/warm"))
                .timeout(limit)
                .json(&WarmRequest {
                    instances: remaining,
                })
        },
    )
    .await
    .map(|_| ())
}

fn revision_url(node: &Node, function: &functions::Model, path: &str) -> String {
    let path = format!("/functions/{}{path}", function.revision_id);
    agent_url("http", &node.address, &path)
}

async fn try_nodes(
    state: &AppState,
    function: &functions::Model,
    instances: i32,
    request: impl Fn(&Node, usize) -> RequestBuilder,
) -> Result<Response, DispatchError> {
    if function.current_version_id.is_none() {
        return Err(DispatchError::NotDeployed);
    }
    let mut remaining = instances.unsigned_abs() as usize;
    for node in nodes::preferred(&state.db_conn, function.id, MAX_NODES_TRIED).await? {
        let send = || request(&node, remaining);
        match call_node(state, function, &node, send).await? {
            Reply::Completed(response) => return Ok(response),
            Reply::Full { instances } => remaining = remaining.saturating_sub(instances),
            Reply::Unreachable => {}
        }
        if remaining == 0 {
            return Err(DispatchError::LimitReached);
        }
    }
    Err(DispatchError::NoCapacity)
}

async fn call_node(
    state: &AppState,
    function: &functions::Model,
    node: &Node,
    request: impl Fn() -> RequestBuilder,
) -> Result<Reply, DispatchError> {
    let Some(ticket) = ticket(state, node, function.revision_id).await else {
        return Ok(Reply::Unreachable);
    };
    let first = send(node, request(), &ticket).await?;
    let unregistered = first
        .as_ref()
        .is_some_and(|response| outcome_of(response) == Some(Outcome::Unregistered));
    if !unregistered {
        return interpret(first);
    }
    let spec = spec::load(state, function).await?;
    let registration = CLIENT
        .put(revision_url(node, function, ""))
        .timeout(Duration::from_secs(TRANSFER_ALLOWANCE_SECONDS))
        .json(&spec);
    let registered = send(node, registration, &ticket)
        .await?
        .is_some_and(|response| response.status().is_success());
    if !registered {
        return Ok(Reply::Unreachable);
    }
    interpret(send(node, request(), &ticket).await?)
}

async fn ticket(state: &AppState, node: &Node, revision_id: Uuid) -> Option<String> {
    let key = format!("{}/{revision_id}", node.id);
    if let Some(ticket) = TICKETS.get(&key) {
        return Some(ticket);
    }
    let ticket = fetch_proxy_ticket(state, node.id, &ticket_scope(revision_id))
        .await
        .ok()?;
    TICKETS.insert(&key, ticket.clone());
    Some(ticket)
}

async fn send(
    node: &Node,
    request: RequestBuilder,
    ticket: &str,
) -> Result<Option<Response>, DispatchError> {
    match request.header(PROXY_TICKET_HEADER, ticket).send().await {
        Ok(response) => Ok(Some(response)),
        Err(error) if error.is_connect() => {
            tracing::warn!(agent_id = %node.id, error = %error, "function node is unreachable");
            Ok(None)
        }
        Err(error) => {
            tracing::warn!(agent_id = %node.id, error = %error, "function node lost the invocation");
            Err(DispatchError::Interrupted)
        }
    }
}

fn outcome_of(response: &Response) -> Option<Outcome> {
    Outcome::parse(response.headers().get(OUTCOME_HEADER)?.to_str().ok()?)
}

fn interpret(response: Option<Response>) -> Result<Reply, DispatchError> {
    let Some(response) = response else {
        return Ok(Reply::Unreachable);
    };
    match outcome_of(&response) {
        Some(Outcome::Completed) => Ok(Reply::Completed(response)),
        Some(Outcome::InstanceLimit) => Err(DispatchError::LimitReached),
        Some(Outcome::NodeCapacity) => Ok(Reply::Full {
            instances: running_instances(&response),
        }),
        Some(Outcome::Failed) => Err(DispatchError::Failed(log_of(response.headers()))),
        Some(Outcome::TimedOut) => Err(DispatchError::TimedOut(log_of(response.headers()))),
        Some(Outcome::Unregistered) | None => {
            tracing::warn!(status = %response.status(), "function node refused the invocation");
            Ok(Reply::Unreachable)
        }
    }
}

fn running_instances(response: &Response) -> usize {
    response
        .headers()
        .get(INSTANCES_HEADER)
        .and_then(|value| value.to_str().ok()?.parse().ok())
        .unwrap_or(0)
}
