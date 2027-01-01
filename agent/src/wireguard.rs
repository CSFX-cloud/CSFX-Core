use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use tracing::{info, warn};

use crate::cmd;

const PEERS_PER_CALL: usize = 500;
const PEER_CACHE_FILE: &str = "/var/lib/csfx-agent/mgmt-peers.json";

#[derive(Serialize, Deserialize)]
pub struct Peer {
    pub public_key: String,
    pub endpoint: Option<String>,
    pub allowed_ips: String,
}

pub const MGMT_INTERFACE_NAME: &str = "wgmgmt0";

pub async fn ensure_mgmt_interface(
    private_key_b64: &str,
    listen_port: u16,
    tunnel_ip: &str,
) -> Result<()> {
    let iface = MGMT_INTERFACE_NAME;

    if !cmd::link_exists(iface).await? {
        cmd::ip(&["link", "add", "dev", iface, "type", "wireguard"]).await?;
        set_private_key(iface, private_key_b64).await?;
        cmd::wg(&["set", iface, "listen-port", &listen_port.to_string()]).await?;
    }
    ensure_address(iface, tunnel_ip).await?;
    cmd::ip(&["link", "set", "up", "dev", iface]).await?;

    info!(iface = %iface, tunnel_ip = %tunnel_ip, "Management WireGuard interface ready");

    Ok(())
}

async fn ensure_address(iface: &str, tunnel_ip: &str) -> Result<()> {
    let wanted = format!("{}/32", tunnel_ip);
    if cmd::address_assigned(iface, &wanted).await? {
        return Ok(());
    }
    cmd::ip(&["address", "flush", "dev", iface]).await?;
    cmd::ip(&["address", "add", &wanted, "dev", iface]).await
}

pub fn save_peer_cache(peers: &[Peer]) -> Result<()> {
    let data = serde_json::to_string(peers).context("failed to serialize peer cache")?;
    std::fs::write(PEER_CACHE_FILE, data).context("failed to write peer cache")
}

pub async fn load_peer_cache() -> Result<Vec<Peer>> {
    match tokio::fs::read_to_string(PEER_CACHE_FILE).await {
        Ok(data) => serde_json::from_str(&data).context("failed to parse peer cache"),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(err) => Err(err).context("failed to read peer cache"),
    }
}

pub async fn apply_mgmt_peers(peers: &[Peer]) -> Result<()> {
    remove_stale_peers(MGMT_INTERFACE_NAME, peers).await?;
    add_mgmt_peers(peers).await
}

pub async fn add_mgmt_peers(peers: &[Peer]) -> Result<()> {
    let configured = set_peers(MGMT_INTERFACE_NAME, peers).await;
    add_missing_routes(MGMT_INTERFACE_NAME, peers).await;
    configured
}

async fn add_missing_routes(iface: &str, peers: &[Peer]) {
    let current = match list_routes(iface).await {
        Ok(listing) => parse_routes(&listing),
        Err(e) => {
            warn!(iface = %iface, error = %e, "Failed to list routes");
            HashSet::new()
        }
    };
    let missing = peers
        .iter()
        .flat_map(|peer| peer.allowed_ips.split(','))
        .map(str::trim)
        .filter(|cidr| !current.contains(host_or_range(cidr)));
    for cidr in missing {
        if let Err(e) = set_route(iface, cidr).await {
            warn!(allowed_ips = %cidr, error = %e, "Failed to set management route");
        }
    }
}

pub fn rg_interface_name(resource_group_id: &str) -> String {
    format!("wgrg{:08x}", crate::spec::fnv1a32(resource_group_id))
}

pub fn udp_port_is_free(port: u16) -> bool {
    std::net::UdpSocket::bind(("0.0.0.0", port)).is_ok()
}

pub async fn ensure_rg_interface(
    local_state: &crate::local_state::LocalState,
    resource_group_id: &str,
    private_key_b64: &str,
) -> Result<String> {
    let listen_port = local_state
        .wg_port(resource_group_id, udp_port_is_free)
        .await?;
    ensure_interface(resource_group_id, private_key_b64, listen_port).await
}

pub async fn ensure_interface(
    resource_group_id: &str,
    private_key_b64: &str,
    listen_port: u16,
) -> Result<String> {
    let iface = rg_interface_name(resource_group_id);
    let created = !cmd::link_exists(&iface).await?;

    if created {
        cmd::ip(&["link", "add", "dev", &iface, "type", "wireguard"]).await?;
    }
    if let Err(error) = configure_interface(&iface, private_key_b64, listen_port).await {
        if created {
            if let Err(cleanup) = remove_interface(&iface).await {
                warn!(iface = %iface, error = %cleanup, "Failed to remove half configured WireGuard interface");
            }
        }
        return Err(error);
    }

    info!(resource_group_id = %resource_group_id, iface = %iface, "WireGuard interface ready");

    Ok(iface)
}

async fn configure_interface(iface: &str, private_key_b64: &str, listen_port: u16) -> Result<()> {
    set_private_key(iface, private_key_b64).await?;
    cmd::wg(&["set", iface, "listen-port", &listen_port.to_string()]).await?;
    cmd::ip(&["link", "set", "up", "dev", iface]).await
}

pub async fn set_route(iface: &str, cidr: &str) -> Result<()> {
    cmd::ip(&["route", "add", cidr, "dev", iface]).await
}

pub async fn sync_host_routes(iface: &str, desired: &HashSet<String>) -> Result<Vec<String>> {
    let current = list_host_routes(iface).await?;

    for stale in current.difference(desired) {
        cmd::ip(&["route", "del", &format!("{}/32", stale), "dev", iface]).await?;
    }

    let added: Vec<String> = desired.difference(&current).cloned().collect();
    for address in &added {
        cmd::ip(&["route", "replace", &format!("{}/32", address), "dev", iface]).await?;
    }

    Ok(added)
}

async fn list_host_routes(iface: &str) -> Result<HashSet<String>> {
    Ok(parse_host_routes(&list_routes(iface).await?))
}

async fn list_routes(iface: &str) -> Result<String> {
    cmd::stdout("ip", &["-4", "route", "show", "dev", iface]).await
}

fn host_or_range(destination: &str) -> &str {
    destination.strip_suffix("/32").unwrap_or(destination)
}

fn parse_routes(listing: &str) -> HashSet<String> {
    listing
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .map(|destination| host_or_range(destination).to_string())
        .collect()
}

fn parse_host_routes(listing: &str) -> HashSet<String> {
    parse_routes(listing)
        .into_iter()
        .filter(|destination| destination.parse::<std::net::Ipv4Addr>().is_ok())
        .collect()
}

fn parse_peer_keys(listing: &str) -> Vec<String> {
    listing
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect()
}

fn peer_arguments(peer: &Peer) -> Vec<String> {
    let mut args = vec![
        "peer".to_string(),
        peer.public_key.clone(),
        "allowed-ips".to_string(),
        peer.allowed_ips.clone(),
    ];
    if let Some(endpoint) = &peer.endpoint {
        args.extend([
            "endpoint".to_string(),
            endpoint.clone(),
            "persistent-keepalive".to_string(),
            "25".to_string(),
        ]);
    }
    args
}

pub async fn remove_interface(iface: &str) -> Result<()> {
    cmd::delete_link(iface).await?;
    info!(iface = %iface, "WireGuard interface removed");
    Ok(())
}

pub async fn set_peers(iface: &str, peers: &[Peer]) -> Result<()> {
    let mut rejected = 0;
    for batch in peers.chunks(PEERS_PER_CALL) {
        let Err(error) = set_peer_batch(iface, batch).await else {
            continue;
        };
        warn!(iface = %iface, peers = batch.len(), error = %error, "Failed to set WireGuard peers together, setting them one by one");
        for peer in batch {
            if let Err(e) = set_peer_batch(iface, std::slice::from_ref(peer)).await {
                warn!(iface = %iface, public_key = %peer.public_key, error = %e, "Failed to set WireGuard peer");
                rejected += 1;
            }
        }
    }
    anyhow::ensure!(
        rejected == 0,
        "{rejected} WireGuard peers were rejected iface={iface}"
    );
    Ok(())
}

async fn set_peer_batch(iface: &str, peers: &[Peer]) -> Result<()> {
    let peer_args: Vec<String> = peers.iter().flat_map(peer_arguments).collect();
    let mut args = vec!["set", iface];
    args.extend(peer_args.iter().map(String::as_str));
    cmd::wg(&args).await
}

pub async fn reconcile_peers(iface: &str, peers: &[Peer]) -> Result<()> {
    remove_stale_peers(iface, peers).await?;
    set_peers(iface, peers).await
}

async fn remove_stale_peers(iface: &str, peers: &[Peer]) -> Result<()> {
    let current = list_peer_public_keys(iface).await?;
    let desired: HashSet<&str> = peers.iter().map(|p| p.public_key.as_str()).collect();

    for stale_key in current.iter().filter(|k| !desired.contains(k.as_str())) {
        cmd::wg(&["set", iface, "peer", stale_key, "remove"]).await?;
        info!(iface = %iface, public_key = %stale_key, "Removed stale WireGuard peer");
    }
    Ok(())
}

async fn list_peer_public_keys(iface: &str) -> Result<Vec<String>> {
    Ok(parse_peer_keys(
        &cmd::stdout("wg", &["show", iface, "peers"]).await?,
    ))
}

async fn set_private_key(iface: &str, private_key_b64: &str) -> Result<()> {
    let args = ["set", iface, "private-key", "/dev/stdin"];
    let output = cmd::run_with_input("wg", &args, private_key_b64).await?;
    anyhow::ensure!(
        output.status.success(),
        "wg set private-key failed iface={iface} stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interface_name_is_stable_and_prefixed() {
        let name = rg_interface_name("rg-1");
        assert_eq!(name, rg_interface_name("rg-1"));
        assert_ne!(name, rg_interface_name("rg-2"));
        assert!(name.starts_with("wgrg"));
        assert_eq!(name.len(), 12);
        assert!(name.len() <= 15);
    }

    #[test]
    fn peer_round_trips_through_json() {
        let peers = vec![Peer {
            public_key: "key".to_string(),
            endpoint: None,
            allowed_ips: "10.0.0.1/32".to_string(),
        }];
        let raw = serde_json::to_string(&peers).unwrap();
        let parsed: Vec<Peer> = serde_json::from_str(&raw).unwrap();
        assert_eq!(parsed[0].public_key, "key");
        assert!(parsed[0].endpoint.is_none());
        assert_eq!(parsed[0].allowed_ips, "10.0.0.1/32");
    }

    #[test]
    fn host_routes_keep_only_ipv4_destinations() {
        let listing = "10.0.0.5 scope link\n10.0.0.6/32 scope link\n10.0.1.0/24 proto kernel\ndefault via 10.0.0.1\n\n";
        let routes = parse_host_routes(listing);
        assert_eq!(routes.len(), 2);
        assert!(routes.contains("10.0.0.5"));
        assert!(routes.contains("10.0.0.6"));
    }

    #[test]
    fn peer_keys_skip_blank_lines() {
        assert_eq!(
            parse_peer_keys("key-a\n  key-b  \n\n"),
            vec!["key-a".to_string(), "key-b".to_string()]
        );
        assert!(parse_peer_keys("\n").is_empty());
    }

    #[test]
    fn peers_with_endpoints_get_a_keepalive() {
        let mut peer = Peer {
            public_key: "key".to_string(),
            endpoint: None,
            allowed_ips: "10.0.0.1/32".to_string(),
        };
        assert_eq!(
            peer_arguments(&peer),
            ["peer", "key", "allowed-ips", "10.0.0.1/32"]
        );
        peer.endpoint = Some("192.0.2.1:51820".to_string());
        let args = peer_arguments(&peer);
        assert_eq!(args.len(), 8);
        assert_eq!(
            args[4..],
            ["endpoint", "192.0.2.1:51820", "persistent-keepalive", "25"]
        );
    }

    use crate::testing::FakeTools;

    const IP_MISSING_INTERFACE: &str = r#"case "$*" in "link show"*) exit 1;; esac"#;
    const WG_READS_KEY: &str = r#"case "$*" in *private-key*) cat > /dev/null;; esac"#;

    fn peer(key: &str, endpoint: Option<&str>) -> Peer {
        Peer {
            public_key: key.to_string(),
            endpoint: endpoint.map(str::to_string),
            allowed_ips: format!("10.0.0.{}/32", key.len()),
        }
    }

    #[tokio::test]
    async fn management_interface_is_created_configured_and_addressed() {
        let tools = FakeTools::install(&[("ip", IP_MISSING_INTERFACE), ("wg", WG_READS_KEY)]);

        ensure_mgmt_interface("c2VjcmV0", 51820, "10.100.0.7")
            .await
            .unwrap();

        let ip = tools.calls("ip");
        assert!(ip.contains(&"link add dev wgmgmt0 type wireguard".to_string()));
        assert!(ip.contains(&"address flush dev wgmgmt0".to_string()));
        assert!(ip.contains(&"address add 10.100.0.7/32 dev wgmgmt0".to_string()));
        assert_eq!(ip.last().unwrap(), "link set up dev wgmgmt0");
        let wg = tools.calls("wg");
        assert!(wg.contains(&"set wgmgmt0 private-key /dev/stdin".to_string()));
        assert!(wg.contains(&"set wgmgmt0 listen-port 51820".to_string()));
    }

    #[tokio::test]
    async fn existing_management_interface_keeps_a_matching_address() {
        let tools = FakeTools::install(&[(
            "ip",
            r#"case "$*" in "-4 -o addr show"*) echo '5: wgmgmt0 inet 10.100.0.7/32 scope global';; esac"#,
        )]);

        ensure_mgmt_interface("c2VjcmV0", 51820, "10.100.0.7")
            .await
            .unwrap();

        let ip = tools.calls("ip");
        assert!(!ip.iter().any(|call| call.contains("link add")));
        assert!(!ip.iter().any(|call| call.contains("address flush")));
        assert!(tools.calls("wg").is_empty());
    }

    #[tokio::test]
    async fn group_interfaces_are_created_once_and_always_fully_configured() {
        let tools = FakeTools::install(&[("ip", IP_MISSING_INTERFACE), ("wg", WG_READS_KEY)]);

        let name = ensure_interface("rg-1", "c2VjcmV0", 51900).await.unwrap();

        assert_eq!(name, rg_interface_name("rg-1"));
        assert!(tools
            .calls("ip")
            .contains(&format!("link add dev {name} type wireguard")));
        drop(tools);

        let tools = FakeTools::install(&[("ip", SUCCEEDING), ("wg", WG_READS_KEY)]);
        ensure_interface("rg-1", "c2VjcmV0", 51900).await.unwrap();
        let ip = tools.calls("ip");
        assert!(!ip.iter().any(|call| call.contains("link add")));
        assert!(ip.iter().any(|call| call.contains("link set up dev")));
        assert!(!tools.calls("wg").is_empty());
    }

    #[tokio::test]
    async fn a_rejected_listen_port_removes_the_new_interface() {
        let tools = FakeTools::install(&[
            ("ip", IP_MISSING_INTERFACE),
            (
                "wg",
                r#"case "$*" in *private-key*) cat > /dev/null;; *listen-port*) echo 'Address already in use' >&2; exit 1;; esac"#,
            ),
        ]);

        let error = ensure_interface("rg-1", "c2VjcmV0", 51900).await;

        assert!(error.is_err());
        let name = rg_interface_name("rg-1");
        assert!(tools.calls("ip").contains(&format!("link delete {name}")));
        assert!(!tools
            .calls("ip")
            .iter()
            .any(|call| call.contains("link set up")));
    }

    const SUCCEEDING: &str = "exit 0";

    #[tokio::test]
    async fn peers_are_configured_with_keepalive_only_when_reachable() {
        let tools = FakeTools::install(&[("wg", SUCCEEDING)]);

        set_peers(
            "wg0",
            &[peer("a", Some("192.0.2.1:51820")), peer("bb", None)],
        )
        .await
        .unwrap();

        assert_eq!(
            tools.calls("wg"),
            ["set wg0 peer a allowed-ips 10.0.0.1/32 endpoint 192.0.2.1:51820 persistent-keepalive 25 peer bb allowed-ips 10.0.0.2/32"]
        );
    }

    #[tokio::test]
    async fn a_rejected_peer_does_not_keep_the_others_out() {
        let tools = FakeTools::install(&[("wg", r#"case "$*" in *"peer bad "*) exit 1;; esac"#)]);

        let result = set_peers("wg0", &[peer("bad", None), peer("good", None)]).await;

        assert!(result
            .unwrap_err()
            .to_string()
            .contains("1 WireGuard peers"));
        assert_eq!(
            tools.calls("wg").last().unwrap(),
            "set wg0 peer good allowed-ips 10.0.0.4/32"
        );
    }

    #[tokio::test]
    async fn many_known_peers_need_a_constant_number_of_processes() {
        let peers: Vec<Peer> = (0..200)
            .map(|index| Peer {
                public_key: format!("key-{index}"),
                endpoint: None,
                allowed_ips: format!("10.100.0.{index}/32, 10.7.{index}.0/24"),
            })
            .collect();
        let tools = FakeTools::install(&[
            ("wg", "exit 0"),
            (
                "ip",
                r#"i=0; while [ $i -lt 200 ]; do echo "10.100.0.$i scope link"; echo "10.7.$i.0/24 scope link"; i=$((i+1)); done"#,
            ),
        ]);

        apply_mgmt_peers(&peers).await.unwrap();

        assert_eq!(tools.calls("wg").len(), 2);
        assert_eq!(tools.calls("ip"), ["-4 route show dev wgmgmt0"]);
    }

    #[tokio::test]
    async fn stale_peers_are_removed_during_reconciliation() {
        let tools = FakeTools::install(&[(
            "wg",
            r#"case "$*" in "show wg0 peers") printf '%s\n' keep old;; esac"#,
        )]);

        reconcile_peers("wg0", &[peer("keep", None)]).await.unwrap();

        let calls = tools.calls("wg");
        assert!(calls.contains(&"set wg0 peer old remove".to_string()));
        assert!(!calls.contains(&"set wg0 peer keep remove".to_string()));
        assert!(calls
            .iter()
            .any(|call| call.starts_with("set wg0 peer keep allowed-ips")));
    }

    #[tokio::test]
    async fn reconciliation_fails_when_the_peer_listing_fails() {
        let _tools = FakeTools::install(&[("wg", "echo nope >&2\nexit 1")]);

        let error = reconcile_peers("wg0", &[]).await.unwrap_err().to_string();

        assert!(error.contains("wg command failed"));
    }

    #[tokio::test]
    async fn management_peers_get_routes_and_route_errors_are_tolerated() {
        let tools = FakeTools::install(&[
            ("wg", "case \"$*\" in \"show\"*) ;; esac"),
            ("ip", "echo 'RTNETLINK: boom' >&2\nexit 2"),
        ]);

        apply_mgmt_peers(&[peer("a", None), peer("bb", None)])
            .await
            .unwrap();

        let routes = tools.calls("ip");
        assert_eq!(routes.len(), 3);
        assert!(routes[1].starts_with("route add 10.0.0.1/32 dev wgmgmt0"));
    }

    #[tokio::test]
    async fn existing_routes_are_not_an_error() {
        {
            let _tools =
                FakeTools::install(&[("ip", "echo 'RTNETLINK answers: File exists' >&2\nexit 2")]);
            set_route("wg0", "10.0.0.0/24").await.unwrap();
        }
        let _tools = FakeTools::install(&[("ip", "echo 'bad' >&2\nexit 2")]);
        let error = set_route("wg0", "10.0.0.0/24")
            .await
            .unwrap_err()
            .to_string();
        assert!(error.contains("ip command failed"));
    }

    #[tokio::test]
    async fn host_routes_are_synchronised_to_the_desired_set() {
        let tools = FakeTools::install(&[(
            "ip",
            r#"case "$*" in "-4 route show"*) printf '%s\n' '10.0.0.5 scope link' '10.0.0.6/32 scope link' 'default via 10.0.0.1';; esac"#,
        )]);
        let desired: HashSet<String> = ["10.0.0.6", "10.0.0.7"].map(String::from).into();

        let added = sync_host_routes("wg0", &desired).await.unwrap();

        assert_eq!(added, vec!["10.0.0.7".to_string()]);
        let calls = tools.calls("ip");
        assert!(calls.contains(&"route del 10.0.0.5/32 dev wg0".to_string()));
        assert!(calls.contains(&"route replace 10.0.0.7/32 dev wg0".to_string()));
        assert!(!calls
            .iter()
            .any(|call| call.contains("10.0.0.6/32 dev wg0") && call.starts_with("route replace")));
    }

    #[tokio::test]
    async fn host_route_listing_failures_are_reported() {
        let _tools = FakeTools::install(&[("ip", "echo bad >&2\nexit 1")]);

        let error = sync_host_routes("wg0", &HashSet::new())
            .await
            .unwrap_err()
            .to_string();

        assert!(error.contains("ip command failed"));
    }

    #[tokio::test]
    async fn removing_a_missing_interface_succeeds() {
        {
            let tools = FakeTools::install(&[("ip", SUCCEEDING)]);
            remove_interface("wg0").await.unwrap();
            assert_eq!(tools.calls("ip"), vec!["link delete wg0".to_string()]);
        }
        {
            let _tools =
                FakeTools::install(&[("ip", "echo 'Cannot find device \"wg0\"' >&2\nexit 1")]);
            remove_interface("wg0").await.unwrap();
        }
        let _tools = FakeTools::install(&[("ip", "echo denied >&2\nexit 1")]);
        assert!(remove_interface("wg0").await.is_err());
    }

    #[tokio::test]
    async fn failing_commands_surface_their_arguments() {
        let _tools = FakeTools::install(&[("ip", "exit 1"), ("wg", "exit 1")]);

        assert!(cmd::ip(&["link", "show"])
            .await
            .unwrap_err()
            .to_string()
            .contains("ip command failed"));
        assert!(cmd::wg(&["show"])
            .await
            .unwrap_err()
            .to_string()
            .contains("wg command failed"));
        assert!(set_private_key("wg0", "key").await.is_err());
    }
}
