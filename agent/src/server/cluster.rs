use anyhow::{Context, Result};
use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tracing::warn;

use super::{authorize, ServerState};
use crate::runtime::Runtime;

const LIST_SCRIPT: &str = concat!(
    "stty -echo -onlcr; export KUBECONFIG=/etc/rancher/rke2/rke2.yaml; ",
    "k='/var/lib/rancher/rke2/bin/kubectl --request-timeout=10s'; echo __CSFX_BE\"\"GIN__; ",
    "$k get nodes --no-headers -o custom-columns='N:.metadata.name,",
    "R:.status.conditions[?(@.type==\"Ready\")].status,V:.status.nodeInfo.kubeletVersion' ",
    "&& echo __CSFX_PODS__ && $k get pods -A --no-headers -o custom-columns=",
    "'S:.metadata.namespace,N:.metadata.name,P:.status.phase,H:.spec.nodeName,",
    "R:.status.containerStatuses[*].ready' && echo __CSFX_SERVICES__ && ",
    "$k get services -A --no-headers -o custom-columns=",
    "'S:.metadata.namespace,N:.metadata.name,T:.spec.type,I:.spec.clusterIP,",
    "P:.spec.ports[*].port'; echo __CSFX_E\"\"ND__; exit\n",
);
const BEGIN_MARKER: &str = "__CSFX_BEGIN__";
const END_MARKER: &str = "__CSFX_END__";
const READ_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_OUTPUT_BYTES: usize = 1024 * 1024;

fn between_markers(output: &str) -> Option<&str> {
    let (_, rest) = output.split_once(BEGIN_MARKER)?;
    let (body, _) = rest.split_once(END_MARKER)?;
    Some(body)
}

async fn read_listing(mut output: impl AsyncRead + Unpin) -> Result<String> {
    let mut collected = Vec::new();
    let mut buffer = [0u8; 4096];
    while collected.len() < MAX_OUTPUT_BYTES {
        let read = output.read(&mut buffer).await?;
        collected.extend_from_slice(&buffer[..read]);
        if let Some(body) = between_markers(&String::from_utf8_lossy(&collected)) {
            return Ok(body.to_string());
        }
        anyhow::ensure!(read > 0, "guest closed the session");
    }
    anyhow::bail!("cluster listing is too large")
}

async fn list_in_guest(state: &ServerState, container_id: &str) -> Result<String> {
    let mut session = state.firecracker.exec(container_id).await?;
    session.input.write_all(LIST_SCRIPT.as_bytes()).await?;
    tokio::time::timeout(READ_TIMEOUT, read_listing(session.output))
        .await
        .context("timed out listing the cluster")?
}

pub(super) async fn cluster_handler(
    State(state): State<ServerState>,
    Path(workload_id): Path<String>,
    headers: HeaderMap,
) -> Result<String, (StatusCode, String)> {
    authorize(&state, &headers, &workload_id)?;
    let container_id = state.workloads.handle(&workload_id).await.ok_or((
        StatusCode::NOT_FOUND,
        "workload not running here".to_string(),
    ))?;
    list_in_guest(&state, &container_id).await.map_err(|e| {
        warn!(workload_id = %workload_id, error = %e, "failed to list cluster");
        (StatusCode::BAD_GATEWAY, e.to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn listing_ignores_the_echoed_script_and_the_prompt() {
        let output = format!("$ {LIST_SCRIPT}# __CSFX_BEGIN__\nrow\n__CSFX_END__\n");

        let body = read_listing(output.as_bytes()).await.unwrap();

        assert_eq!(body, "\nrow\n");
    }
}
