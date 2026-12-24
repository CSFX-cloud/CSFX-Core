use anyhow::{Context, Result};
use std::net::Ipv4Addr;

use crate::cmd;
use crate::firecracker::runtime::GuestNetwork;
use crate::nftables::apply_script;

pub(crate) const TAP_PREFIX: &str = "fcfn";
const TABLE: &str = "inet csfx";
const NAT_TABLE: &str = "ip csfx_nat";
const FORWARD_CHAIN: &str = "function_forward";
const INPUT_CHAIN: &str = "function_input";
const SNAT_CHAIN: &str = "function_snat";
const LINK_POOL_BASE: u32 = u32::from_be_bytes([100, 64, 0, 0]);
const LINK_POOL_SLOTS: u32 = 1 << 20;
const LINK_ADDRESSES: u32 = 4;
const LINK_PREFIX: &str = "30";
const INTERNAL_RANGES: &str = "0.0.0.0/8, 10.0.0.0/8, 100.64.0.0/10, 127.0.0.0/8, 169.254.0.0/16, 172.16.0.0/12, 192.168.0.0/16, 198.18.0.0/15, 224.0.0.0/3";
const RESOLVER_FILES: [&str; 2] = ["/run/systemd/resolve/resolv.conf", "/etc/resolv.conf"];
const FALLBACK_RESOLVER: Ipv4Addr = Ipv4Addr::new(1, 1, 1, 1);

struct Link {
    host: Ipv4Addr,
    guest: Ipv4Addr,
}

impl Link {
    fn of(vsock_cid: u32) -> Self {
        let base = LINK_POOL_BASE + vsock_cid % LINK_POOL_SLOTS * LINK_ADDRESSES;
        Self {
            host: Ipv4Addr::from(base + 1),
            guest: Ipv4Addr::from(base + 2),
        }
    }
}

pub fn tap_name(vsock_cid: u32) -> String {
    format!("{TAP_PREFIX}{vsock_cid}")
}

pub async fn guest_network(vsock_cid: u32) -> GuestNetwork {
    let link = Link::of(vsock_cid);
    GuestNetwork {
        ip: link.guest.to_string(),
        prefix: LINK_PREFIX.to_string(),
        gateway: Some(link.host.to_string()),
        dns: Some(resolver().await.to_string()),
        search: ".".to_string(),
    }
}

pub async fn attach_tap(tap_device: &str, vsock_cid: u32) -> Result<()> {
    let address = format!("{}/{LINK_PREFIX}", Link::of(vsock_cid).host);
    apply_script(&ruleset(resolver().await))
        .await
        .context("failed to apply function egress rules")?;
    cmd::ip(&["addr", "add", &address, "dev", tap_device])
        .await
        .with_context(|| format!("failed to assign function gateway address iface={tap_device}"))
}

async fn resolver() -> Ipv4Addr {
    for path in RESOLVER_FILES {
        let contents = tokio::fs::read_to_string(path).await.unwrap_or_default();
        if let Some(address) = first_resolver(&contents) {
            return address;
        }
    }
    FALLBACK_RESOLVER
}

fn first_resolver(contents: &str) -> Option<Ipv4Addr> {
    contents
        .lines()
        .filter_map(|line| line.trim().strip_prefix("nameserver"))
        .filter_map(|address| address.trim().parse::<Ipv4Addr>().ok())
        .find(|address| !address.is_loopback())
}

fn chain(table: &str, name: &str, kind: &str, rules: &[String]) -> Vec<String> {
    let mut lines = vec![
        format!("add chain {table} {name} {{ type {kind} ; policy accept ; }}"),
        format!("flush chain {table} {name}"),
    ];
    lines.extend(
        rules
            .iter()
            .map(|rule| format!("add rule {table} {name} {rule}")),
    );
    lines
}

fn ruleset(resolver: Ipv4Addr) -> String {
    let from = format!("iifname \"{TAP_PREFIX}*\"");
    let to = format!("oifname \"{TAP_PREFIX}*\"");
    let mut lines = vec![
        format!("add table {TABLE}"),
        format!("add table {NAT_TABLE}"),
    ];
    lines.extend(chain(
        TABLE,
        FORWARD_CHAIN,
        "filter hook forward priority -10",
        &[
            format!("{from} fib saddr . iif oif missing drop"),
            format!("{from} ip daddr {resolver} meta l4proto {{ tcp, udp }} th dport 53 accept"),
            format!("{from} ip daddr {{ {INTERNAL_RANGES} }} drop"),
            format!("{from} meta nfproto != ipv4 drop"),
            format!("{to} ct state established,related accept"),
            format!("{to} drop"),
        ],
    ));
    lines.extend(chain(
        TABLE,
        INPUT_CHAIN,
        "filter hook input priority -10",
        &[format!("{from} drop")],
    ));
    lines.extend(chain(
        NAT_TABLE,
        SNAT_CHAIN,
        "nat hook postrouting priority 99",
        &[format!("{from} masquerade")],
    ));
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neighbouring_instances_get_separate_links() {
        let first = Link::of(3);
        let second = Link::of(4);
        assert_eq!(first.host, Ipv4Addr::new(100, 64, 0, 13));
        assert_eq!(first.guest, Ipv4Addr::new(100, 64, 0, 14));
        assert_eq!(second.host, Ipv4Addr::new(100, 64, 0, 17));
        assert_eq!(
            Link::of(LINK_POOL_SLOTS - 1).guest,
            Ipv4Addr::new(100, 127, 255, 254)
        );
        assert!(tap_name(u32::MAX).len() <= 15);
    }

    #[test]
    fn local_stub_resolvers_are_skipped() {
        assert_eq!(
            first_resolver("nameserver 127.0.0.53\nnameserver ::1\nnameserver 9.9.9.9\n"),
            Some(Ipv4Addr::new(9, 9, 9, 9))
        );
        assert_eq!(first_resolver("nameserver 127.0.0.53\n"), None);
    }

    #[test]
    fn only_dns_reaches_an_internal_resolver() {
        let rules = ruleset(Ipv4Addr::new(10, 0, 0, 1));
        let accept = rules.find("ip daddr 10.0.0.1 meta l4proto").unwrap();
        let drop = rules.find("10.0.0.0/8, 100.64.0.0/10").unwrap();
        assert!(accept < drop);
        assert!(rules.find("fib saddr . iif oif missing drop").unwrap() < accept);
        assert!(rules.contains("function_input iifname \"fcfn*\" drop"));
    }
}
