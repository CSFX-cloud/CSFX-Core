use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
};

use super::guest_script::run_in_workload;
use super::ServerState;

const LIST_SCRIPT: &str = concat!(
    "export KUBECONFIG=/etc/rancher/rke2/rke2.yaml; ",
    "k='/var/lib/rancher/rke2/bin/kubectl --request-timeout=10s'; ",
    "$k get nodes --no-headers -o custom-columns='N:.metadata.name,",
    "R:.status.conditions[?(@.type==\"Ready\")].status,V:.status.nodeInfo.kubeletVersion' ",
    "&& echo __CSFX_PODS__ && $k get pods -A --no-headers -o custom-columns=",
    "'S:.metadata.namespace,N:.metadata.name,P:.status.phase,H:.spec.nodeName,",
    "R:.status.containerStatuses[*].ready' && echo __CSFX_SERVICES__ && ",
    "$k get services -A --no-headers -o custom-columns=",
    "'S:.metadata.namespace,N:.metadata.name,T:.spec.type,I:.spec.clusterIP,",
    "P:.spec.ports[*].port'",
);

pub(super) async fn cluster_handler(
    State(state): State<ServerState>,
    Path(workload_id): Path<String>,
    headers: HeaderMap,
) -> Result<String, (StatusCode, String)> {
    run_in_workload(&state, &headers, &workload_id, LIST_SCRIPT).await
}
