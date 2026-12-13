use anyhow::{Context, Result};

use crate::nftables::apply_script;

const TABLE_NAME: &str = "csfx_guard";

pub struct GuestSource {
    pub mac_address: String,
    pub ip: Option<String>,
}

pub async fn bind_source(tap_device: &str, source: &GuestSource) -> Result<()> {
    apply_script(&ruleset(tap_device, source))
        .await
        .with_context(|| format!("failed to bind guest source addresses to {tap_device}"))
}

pub async fn release_source(tap_device: &str) -> Result<()> {
    let mut lines = chain_reset(tap_device);
    lines.push(format!("delete chain bridge {TABLE_NAME} {tap_device}"));
    apply_script(&lines.join("\n"))
        .await
        .with_context(|| format!("failed to release guest source binding of {tap_device}"))
}

fn chain_reset(tap_device: &str) -> Vec<String> {
    vec![
        format!("add table bridge {TABLE_NAME}"),
        format!(
            "add chain bridge {TABLE_NAME} {tap_device} {{ type filter hook prerouting priority -300 ; policy accept ; }}"
        ),
        format!("flush chain bridge {TABLE_NAME} {tap_device}"),
    ]
}

fn ruleset(tap_device: &str, source: &GuestSource) -> String {
    let mac = &source.mac_address;
    let mut verdicts = vec![format!("ether saddr != {mac} drop")];
    if let Some(ip) = &source.ip {
        verdicts.extend([
            format!("ether type ip ip saddr {ip} accept"),
            "ether type ip ip saddr 0.0.0.0 udp dport 67 accept".to_string(),
            format!("ether type arp arp saddr ether {mac} arp saddr ip {{ {ip}, 0.0.0.0 }} accept"),
            "drop".to_string(),
        ]);
    }
    let mut lines = chain_reset(tap_device);
    lines.extend(verdicts.iter().map(|verdict| {
        format!("add rule bridge {TABLE_NAME} {tap_device} iifname \"{tap_device}\" {verdict}")
    }));
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(ip: Option<&str>) -> GuestSource {
        GuestSource {
            mac_address: "52:54:00:00:00:01".to_string(),
            ip: ip.map(str::to_string),
        }
    }

    #[test]
    fn a_tap_only_forwards_its_own_addresses() {
        let rules = ruleset("fctap3", &source(Some("10.0.0.3")));
        let verdicts: Vec<&str> = rules
            .lines()
            .filter_map(|line| line.split_once("iifname \"fctap3\" ").map(|(_, rest)| rest))
            .collect();
        assert_eq!(
            verdicts.first(),
            Some(&"ether saddr != 52:54:00:00:00:01 drop")
        );
        assert_eq!(verdicts.last(), Some(&"drop"));
        assert!(verdicts.contains(&"ether type ip ip saddr 10.0.0.3 accept"));
    }

    #[test]
    fn a_tap_without_an_address_is_still_bound_to_its_mac() {
        let rules = ruleset("fctap3", &source(None));
        assert_eq!(rules.matches("add rule").count(), 1);
    }
}
