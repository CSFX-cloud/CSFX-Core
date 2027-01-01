use std::collections::HashMap;
use tracing::{info, warn};

use super::Reconciler;
use crate::{client, rg_network, wireguard};

impl Reconciler {
    pub(super) async fn prepare_networks(&self, workloads: &[client::AssignedWorkload]) {
        self.ensure_group_dns(workloads).await;
        rg_network::record_cidrs(&assigned_ranges(workloads)).await;
    }

    pub(super) async fn sync_mgmt_peers(&self, resource_group_ids: &[String]) {
        let Some(mut wg_peers) = self.fetch_mesh_wg_peers().await else {
            return;
        };
        let client_peers = self.fetch_client_wg_peers(resource_group_ids).await;
        let is_complete = client_peers.iter().all(Option::is_some);
        wg_peers.extend(client_peers.into_iter().flatten().flatten());

        if !is_complete {
            if let Err(e) = wireguard::add_mgmt_peers(&wg_peers).await {
                warn!(error = %e, "Failed to add management WireGuard peers");
            }
            return;
        }

        if let Err(e) = wireguard::apply_mgmt_peers(&wg_peers).await {
            warn!(error = %e, "Failed to sync management WireGuard peers");
            return;
        }

        if let Err(e) = wireguard::save_peer_cache(&wg_peers) {
            warn!(error = %e, "Failed to cache management WireGuard peers");
        }
    }

    pub(super) async fn cleanup_stale_resource_groups(&self) {
        let active_ids = match self.client.fetch_active_resource_group_ids().await {
            Ok(ids) => ids,
            Err(e) => {
                warn!(error = %e, "Failed to fetch active resource group ids");
                return;
            }
        };

        let local_ids = match rg_network::list_rg_ids().await {
            Ok(ids) => ids,
            Err(e) => {
                warn!(error = %e, "Failed to list local resource group bridges");
                return;
            }
        };

        for local_id in local_ids.iter().filter(|id| !active_ids.contains(id)) {
            self.teardown_resource_group(local_id).await;
        }
    }

    async fn teardown_resource_group(&self, resource_group_id: &str) {
        info!(resource_group_id = %resource_group_id, "Tearing down stale resource group network");

        if let Err(e) = self
            .runtimes
            .firecracker
            .teardown_rg_network(resource_group_id)
            .await
        {
            warn!(resource_group_id = %resource_group_id, error = %e, "Failed to tear down stale firecracker resource group network");
        }
        if let Err(e) = self
            .runtimes
            .qemu
            .teardown_rg_network(resource_group_id)
            .await
        {
            warn!(resource_group_id = %resource_group_id, error = %e, "Failed to tear down stale qemu resource group network");
        }
    }

    pub(super) async fn ensure_guest_dhcp(&self, workloads: &[client::AssignedWorkload]) {
        for workload in workloads {
            let (Some(group), Some(cidr)) =
                (&workload.resource_group_id, &workload.resource_group_cidr)
            else {
                continue;
            };
            let config = workload.vm_config.clone().unwrap_or_default();
            let ensured = self
                .runtimes
                .qemu
                .ensure_guest_dhcp(
                    &workload.id,
                    group,
                    cidr,
                    workload.guest_ip.as_deref(),
                    &config.extra_nics,
                )
                .await;
            if let Err(e) = ensured {
                warn!(workload_id = %workload.id, resource_group_id = %group, error = %e, "Failed to ensure guest dhcp");
            }
        }
    }

    async fn ensure_group_dns(&self, workloads: &[client::AssignedWorkload]) {
        let groups: HashMap<&str, &str> = workloads
            .iter()
            .filter_map(|workload| {
                Some((
                    workload.resource_group_id.as_deref()?,
                    workload.resource_group_cidr.as_deref()?,
                ))
            })
            .collect();
        for (resource_group_id, cidr) in groups {
            if let Err(e) = self
                .runtimes
                .firecracker
                .ensure_group_dns(resource_group_id, cidr)
                .await
            {
                warn!(resource_group_id = %resource_group_id, error = %e, "Failed to ensure resource group dns process");
            }
        }
    }

    async fn fetch_mesh_wg_peers(&self) -> Option<Vec<wireguard::Peer>> {
        let peers = match self.client.fetch_mesh_peers().await {
            Ok(peers) => peers,
            Err(e) => {
                warn!(error = %e, "Failed to fetch mesh peers");
                return None;
            }
        };

        let agent_id = self.agent_id.to_string();
        Some(
            peers
                .into_iter()
                .filter(|p| p.agent_id != agent_id)
                .map(|p| wireguard::Peer {
                    public_key: p.wg_public_key,
                    endpoint: Some(p.wg_endpoint),
                    allowed_ips: format!("{}/32", p.wg_tunnel_ip),
                })
                .collect(),
        )
    }

    async fn fetch_client_wg_peers(
        &self,
        resource_group_ids: &[String],
    ) -> Vec<Option<Vec<wireguard::Peer>>> {
        let mut fetched = Vec::with_capacity(resource_group_ids.len() * 2);
        for resource_group_id in resource_group_ids {
            fetched.push(self.fetch_vpn_wg_peers(resource_group_id).await);
            fetched.push(self.fetch_site_wg_peers(resource_group_id).await);
        }
        fetched
    }

    async fn fetch_site_wg_peers(&self, resource_group_id: &str) -> Option<Vec<wireguard::Peer>> {
        let peers = self
            .client
            .fetch_resource_group_site_peers(resource_group_id)
            .await
            .inspect_err(|e| {
                warn!(resource_group_id = %resource_group_id, error = %e, "Failed to fetch resource group site peers");
            })
            .ok()?;
        Some(
            peers
                .into_iter()
                .map(|p| wireguard::Peer {
                    public_key: p.public_key,
                    endpoint: p.endpoint,
                    allowed_ips: p.allowed_ips,
                })
                .collect(),
        )
    }

    async fn fetch_vpn_wg_peers(&self, resource_group_id: &str) -> Option<Vec<wireguard::Peer>> {
        let peers = self
            .client
            .fetch_resource_group_vpn_peers(resource_group_id)
            .await
            .inspect_err(|e| {
                warn!(resource_group_id = %resource_group_id, error = %e, "Failed to fetch resource group vpn peers");
            })
            .ok()?;
        Some(
            peers
                .into_iter()
                .map(|p| wireguard::Peer {
                    public_key: p.client_public_key,
                    endpoint: None,
                    allowed_ips: format!("{}/32", p.client_tunnel_ip),
                })
                .collect(),
        )
    }
}

fn assigned_ranges(workloads: &[client::AssignedWorkload]) -> Vec<(String, String)> {
    let mut ranges: Vec<(String, String)> = workloads
        .iter()
        .filter_map(|w| Some((w.resource_group_id.clone()?, w.resource_group_cidr.clone()?)))
        .collect();
    ranges.sort_unstable();
    ranges.dedup();
    ranges
}

#[cfg(test)]
mod tests {
    use super::super::fixtures::{json_client, local_state, reconciler, workload};
    use super::*;
    use crate::testing::FakeTools;

    const KNOWN_VPN_PEER: &str =
        r#"case "$*" in "show wgmgmt0 peers") printf '%s\n' mesh-key vpn-key;; esac"#;

    fn mesh_peers() -> (&'static str, serde_json::Value) {
        let peer = serde_json::json!({
            "agent_id": "other", "wg_public_key": "mesh-key",
            "wg_endpoint": "192.0.2.1:51820", "wg_tunnel_ip": "10.100.0.2"
        });
        ("/api/agents/mesh-peers", serde_json::json!([peer]))
    }

    async fn synced_peer_calls(routes: &[(&'static str, serde_json::Value)]) -> Vec<String> {
        let tools = FakeTools::install(&[("wg", KNOWN_VPN_PEER), ("ip", "exit 0")]);
        let reconciler = reconciler(json_client(routes).await, local_state());
        reconciler.sync_mgmt_peers(&["rg-1".to_string()]).await;
        tools.calls("wg")
    }

    #[tokio::test]
    async fn a_failed_vpn_peer_fetch_removes_no_peer_but_still_adds_mesh_peers() {
        let sites = (
            "/api/resource-groups/rg-1/site-peers",
            serde_json::json!([]),
        );

        let calls = synced_peer_calls(&[mesh_peers(), sites]).await;

        assert!(!calls.iter().any(|call| call.ends_with("remove")));
        assert!(calls.iter().any(|call| call.contains("peer mesh-key")));
    }

    #[tokio::test]
    async fn a_confirmed_empty_vpn_peer_list_removes_the_peer() {
        let calls = synced_peer_calls(&[
            mesh_peers(),
            (
                "/api/resource-groups/rg-1/site-peers",
                serde_json::json!([]),
            ),
            ("/api/resource-groups/rg-1/vpn-peers", serde_json::json!([])),
        ])
        .await;

        assert!(calls.contains(&"set wgmgmt0 peer vpn-key remove".to_string()));
    }

    #[test]
    fn assigned_ranges_are_unique_and_skip_groups_without_a_range() {
        let mut first = workload("w1", "always", None);
        first.resource_group_id = Some("rg-1".to_string());
        first.resource_group_cidr = Some("10.101.0.0/24".to_string());
        let mut second = first.clone();
        second.id = "w2".to_string();
        let mut without_range = workload("w3", "always", None);
        without_range.resource_group_id = Some("rg-2".to_string());

        let ranges =
            assigned_ranges(&[first, second, without_range, workload("w4", "always", None)]);

        assert_eq!(
            ranges,
            vec![("rg-1".to_string(), "10.101.0.0/24".to_string())]
        );
    }
}
