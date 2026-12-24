use anyhow::{Context, Result};
use axum::http::{HeaderMap, StatusCode};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tracing::warn;

use super::{authorize, ServerState};
use crate::runtime::Runtime;

const BEGIN_MARKER: &str = "__CSFX_BEGIN__";
const END_MARKER: &str = "__CSFX_END__";
const READ_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_OUTPUT_BYTES: usize = 4 * 1024 * 1024;

fn wrapped(script: &str) -> String {
    format!("stty -echo -onlcr; echo __CSFX_BE\"\"GIN__; {script}; echo __CSFX_E\"\"ND__; exit\n")
}

fn between_markers(output: &str) -> Option<&str> {
    let (_, rest) = output.split_once(BEGIN_MARKER)?;
    let (body, _) = rest.split_once(END_MARKER)?;
    Some(body)
}

fn may_hold_end(collected: &[u8], read: usize) -> bool {
    let start = collected.len().saturating_sub(read + END_MARKER.len());
    collected[start..]
        .windows(END_MARKER.len())
        .any(|window| window == END_MARKER.as_bytes())
}

async fn read_output(mut output: impl AsyncRead + Unpin) -> Result<String> {
    let mut collected = Vec::new();
    let mut buffer = [0u8; 4096];
    while collected.len() < MAX_OUTPUT_BYTES {
        let read = output.read(&mut buffer).await?;
        collected.extend_from_slice(&buffer[..read]);
        if may_hold_end(&collected, read) {
            if let Some(body) = between_markers(&String::from_utf8_lossy(&collected)) {
                return Ok(body.to_string());
            }
        }
        anyhow::ensure!(read > 0, "guest closed the session");
    }
    anyhow::bail!("guest output is too large")
}

async fn run(state: &ServerState, container_id: &str, script: &str) -> Result<String> {
    let mut session = state.firecracker.exec(container_id).await?;
    session.input.write_all(wrapped(script).as_bytes()).await?;
    tokio::time::timeout(READ_TIMEOUT, read_output(session.output))
        .await
        .context("timed out waiting for the guest")?
}

pub(super) async fn run_in_workload(
    state: &ServerState,
    headers: &HeaderMap,
    workload_id: &str,
    script: &str,
) -> Result<String, (StatusCode, String)> {
    authorize(state, headers, workload_id)?;
    let container_id = state.workloads.handle(workload_id).await.ok_or((
        StatusCode::NOT_FOUND,
        "workload not running here".to_string(),
    ))?;
    run(state, &container_id, script).await.map_err(|e| {
        warn!(workload_id = %workload_id, error = %e, "guest script failed");
        (StatusCode::BAD_GATEWAY, e.to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn output_ignores_the_echoed_script_and_the_prompt() {
        let echoed = wrapped("list");
        let output = format!("$ {echoed}# {BEGIN_MARKER}\nrow\n{END_MARKER}\n");

        let body = read_output(output.as_bytes()).await.unwrap();

        assert_eq!(body, "\nrow\n");
    }
}
