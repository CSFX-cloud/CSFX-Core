use crate::spec::PortProtocol;
use anyhow::{Context, Result};
use std::process::Stdio;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use tracing::debug;

const TABLE_NAME: &str = "csfx";
const CHAIN_NAME: &str = "rg_isolation";
const BRIDGE_SET_NAME: &str = "rg_bridges";
const NAT_TABLE_NAME: &str = "csfx_nat";
const NAT_CHAIN_NAME: &str = "node_port_dnat";
const SNAT_CHAIN_NAME: &str = "node_port_snat";
const MGMT_GUARD_CHAIN_NAME: &str = "guest_mgmt_guard";
const GUEST_BRIDGE_PATTERN: &str = "csfxrg*";
const GUEST_INPUT_CHAIN_NAME: &str = "guest_input_guard";
const MGMT_NETWORK_SELECTOR: &str = "ip daddr 10.100.0.0/16";
const MGMT_GUARD_SELECTORS: [&str; 2] = ["oifname \"wgmgmt0\"", MGMT_NETWORK_SELECTOR];

pub struct BridgeRules {
    pub name: String,
    pub mesh_iface: Option<String>,
}

pub async fn apply_bridge_rules(bridges: &[BridgeRules]) -> Result<()> {
    apply_script(&ruleset(bridges)).await?;
    debug!(bridges = bridges.len(), "nftables bridge rules applied");
    Ok(())
}

fn ruleset(bridges: &[BridgeRules]) -> String {
    let mut lines = vec![
        format!("add table inet {TABLE_NAME}"),
        format!("add table ip {NAT_TABLE_NAME}"),
        format!(
            "add chain ip {NAT_TABLE_NAME} {NAT_CHAIN_NAME} {{ type nat hook prerouting priority -100 ; policy accept ; }}"
        ),
    ];
    lines.extend(isolation_rules(bridges));
    lines.extend(guard_rules());
    lines.extend(snat_rules(bridges));
    lines.join("\n")
}

fn isolation_rules(bridges: &[BridgeRules]) -> Vec<String> {
    let mut lines = vec![
        format!("add set inet {TABLE_NAME} {BRIDGE_SET_NAME} {{ type ifname ; }}"),
        format!("flush set inet {TABLE_NAME} {BRIDGE_SET_NAME}"),
    ];
    if !bridges.is_empty() {
        let elements: Vec<_> = bridges
            .iter()
            .map(|bridge| format!("\"{}\"", bridge.name))
            .collect();
        lines.push(format!(
            "add element inet {TABLE_NAME} {BRIDGE_SET_NAME} {{ {} }}",
            elements.join(", ")
        ));
    }
    lines.push(format!(
        "add chain inet {TABLE_NAME} {CHAIN_NAME} {{ type filter hook forward priority 0 ; policy accept ; }}"
    ));
    lines.push(format!("flush chain inet {TABLE_NAME} {CHAIN_NAME}"));
    for bridge in bridges {
        lines.push(format!(
            "add rule inet {TABLE_NAME} {CHAIN_NAME} iifname \"{0}\" oifname \"{0}\" accept",
            bridge.name
        ));
    }
    lines.push(format!(
        "add rule inet {TABLE_NAME} {CHAIN_NAME} iifname @{BRIDGE_SET_NAME} oifname @{BRIDGE_SET_NAME} drop"
    ));
    lines
}

fn guard_rules() -> Vec<String> {
    let mut lines = vec![
        format!(
            "add chain inet {TABLE_NAME} {MGMT_GUARD_CHAIN_NAME} {{ type filter hook forward priority -10 ; policy accept ; }}"
        ),
        format!("flush chain inet {TABLE_NAME} {MGMT_GUARD_CHAIN_NAME}"),
    ];
    for selector in MGMT_GUARD_SELECTORS {
        lines.push(format!(
            "add rule inet {TABLE_NAME} {MGMT_GUARD_CHAIN_NAME} iifname \"{GUEST_BRIDGE_PATTERN}\" {selector} drop"
        ));
    }
    lines.extend([
        format!(
            "add chain inet {TABLE_NAME} {GUEST_INPUT_CHAIN_NAME} {{ type filter hook input priority -10 ; policy accept ; }}"
        ),
        format!("flush chain inet {TABLE_NAME} {GUEST_INPUT_CHAIN_NAME}"),
        format!(
            "add rule inet {TABLE_NAME} {GUEST_INPUT_CHAIN_NAME} iifname \"{GUEST_BRIDGE_PATTERN}\" {MGMT_NETWORK_SELECTOR} drop"
        ),
    ]);
    lines
}

fn snat_rules(bridges: &[BridgeRules]) -> Vec<String> {
    let mut lines = vec![
        format!(
            "add chain ip {NAT_TABLE_NAME} {SNAT_CHAIN_NAME} {{ type nat hook postrouting priority 100 ; policy accept ; }}"
        ),
        format!("flush chain ip {NAT_TABLE_NAME} {SNAT_CHAIN_NAME}"),
    ];
    for bridge in bridges {
        if let Some(wg_iface) = &bridge.mesh_iface {
            lines.push(format!(
                "add rule ip {NAT_TABLE_NAME} {SNAT_CHAIN_NAME} iifname \"{}\" oifname \"{wg_iface}\" accept comment \"{}\"",
                bridge.name,
                mesh_comment(&bridge.name)
            ));
        }
    }
    for bridge in bridges {
        let comment = snat_comment(&bridge.name);
        lines.push(format!(
            "add rule ip {NAT_TABLE_NAME} {SNAT_CHAIN_NAME} iifname \"{0}\" ct status dnat masquerade comment \"{comment}\"",
            bridge.name
        ));
        lines.push(format!(
            "add rule ip {NAT_TABLE_NAME} {SNAT_CHAIN_NAME} iifname \"{0}\" oifname != \"{0}\" masquerade comment \"{comment}\"",
            bridge.name
        ));
    }
    lines
}

pub async fn apply_script(script: &str) -> Result<()> {
    let mut child = Command::new("nft")
        .args(["-f", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .context("failed to execute nft")?;
    let mut stdin = child.stdin.take().context("nft stdin is unavailable")?;
    let written = stdin.write_all(script.as_bytes()).await;
    drop(stdin);
    let output = child
        .wait_with_output()
        .await
        .context("failed to wait for nft")?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        anyhow::bail!("nft ruleset failed stderr={}", stderr);
    }
    written.context("failed to send ruleset to nft")
}

fn ensure_node_port_in_range(node_port: u16) -> Result<()> {
    let bound = |name: &str, default: u16| {
        std::env::var(name)
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(default)
    };
    let (start, end) = (
        bound("NODE_PORT_RANGE_START", 30000),
        bound("NODE_PORT_RANGE_END", 32767),
    );
    anyhow::ensure!(
        (start..=end).contains(&node_port),
        "node port {node_port} is outside the allowed range {start}-{end}"
    );
    Ok(())
}

pub async fn add_node_port_dnat(
    workload_id: &str,
    protocol: PortProtocol,
    node_port: u16,
    guest_ip: &str,
    container_port: u16,
) -> Result<()> {
    ensure_node_port_in_range(node_port)?;
    run_nft(&[
        "add",
        "rule",
        "ip",
        NAT_TABLE_NAME,
        NAT_CHAIN_NAME,
        "fib",
        "daddr",
        "type",
        "local",
        protocol.as_str(),
        "dport",
        &node_port.to_string(),
        "dnat",
        "to",
        &format!("{}:{}", guest_ip, container_port),
        "comment",
        &format!("\"{}\"", workload_id),
    ])
    .await
}

pub async fn add_rg_port_dnat(
    workload_id: &str,
    protocol: PortProtocol,
    rg_gateway_ip: &str,
    rg_port: u16,
    guest_ip: &str,
    container_port: u16,
) -> Result<()> {
    run_nft(&[
        "add",
        "rule",
        "ip",
        NAT_TABLE_NAME,
        NAT_CHAIN_NAME,
        "ip",
        "daddr",
        rg_gateway_ip,
        protocol.as_str(),
        "dport",
        &rg_port.to_string(),
        "dnat",
        "to",
        &format!("{}:{}", guest_ip, container_port),
        "comment",
        &format!("\"{}\"", workload_id),
    ])
    .await
}

pub async fn dnat_bridge_port(bridge_name: &str, rg_gateway_ip: &str, port: u16) -> Result<()> {
    run_nft(&[
        "add",
        "rule",
        "ip",
        NAT_TABLE_NAME,
        NAT_CHAIN_NAME,
        "iifname",
        bridge_name,
        "ip",
        "daddr",
        rg_gateway_ip,
        "tcp",
        "dport",
        &port.to_string(),
        "dnat",
        "to",
        &format!("127.0.0.1:{}", port),
        "comment",
        &bridge_dnat_comment(bridge_name),
    ])
    .await
}

fn mesh_comment(bridge_name: &str) -> String {
    format!("{bridge_name}-mesh")
}

fn snat_comment(bridge_name: &str) -> String {
    format!("{bridge_name}-snat")
}

pub async fn remove_node_port_rules(workload_id: &str) -> Result<()> {
    delete_rules_containing(
        "ip",
        NAT_TABLE_NAME,
        NAT_CHAIN_NAME,
        &format!("\"{workload_id}\""),
    )
    .await
}

pub async fn ensure_bridge_dnat(bridge_name: &str, rg_gateway_ip: &str, port: u16) -> Result<()> {
    let comment = bridge_dnat_comment(bridge_name);
    let listing = list_chain("ip", NAT_TABLE_NAME, NAT_CHAIN_NAME).await?;
    if listing.contains(&comment) {
        return Ok(());
    }
    dnat_bridge_port(bridge_name, rg_gateway_ip, port).await
}

pub async fn remove_bridge_dnat(bridge_name: &str) -> Result<()> {
    delete_rules_containing(
        "ip",
        NAT_TABLE_NAME,
        NAT_CHAIN_NAME,
        &bridge_dnat_comment(bridge_name),
    )
    .await
}

fn bridge_dnat_comment(bridge_name: &str) -> String {
    format!("\"{bridge_name}-s3\"")
}

async fn list_chain(family: &str, table: &str, chain: &str) -> Result<String> {
    let output = Command::new("nft")
        .args(["-a", "list", "chain", family, table, chain])
        .output()
        .await
        .context("failed to list nftables rules")?;
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

async fn delete_rules_containing(
    family: &str,
    table: &str,
    chain: &str,
    needle: &str,
) -> Result<()> {
    let listing = list_chain(family, table, chain).await?;
    for handle in rule_handles(&listing, needle) {
        run_nft(&[
            "delete",
            "rule",
            family,
            table,
            chain,
            "handle",
            &handle.to_string(),
        ])
        .await?;
    }

    Ok(())
}

fn rule_handles(listing: &str, needle: &str) -> Vec<u32> {
    listing
        .lines()
        .filter(|line| line.contains(needle))
        .filter_map(|line| line.rsplit("handle ").next()?.trim().parse().ok())
        .collect()
}

async fn run_nft(args: &[&str]) -> Result<()> {
    let output = Command::new("nft")
        .args(args)
        .output()
        .await
        .context("failed to execute nft")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        if stderr.contains("File exists") {
            return Ok(());
        }
        anyhow::bail!("nft command failed args={:?} stderr={}", args, stderr);
    }

    Ok(())
}

pub mod services;
#[cfg(test)]
mod tests;
