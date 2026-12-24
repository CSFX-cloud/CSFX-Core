use std::net::Ipv4Addr;

use super::{NAT_TABLE_NAME, TABLE_NAME};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listener {
    pub port: u16,
    pub target_port: u16,
    pub backends: Vec<Ipv4Addr>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VirtualService {
    pub vip: Ipv4Addr,
    pub listeners: Vec<Listener>,
}

fn dnat_chain(tag: &str) -> String {
    format!("svc_{tag}")
}

fn guard_chain(tag: &str) -> String {
    format!("svcguard_{tag}")
}

pub fn script(tag: &str, ingress: &[String], services: &[VirtualService]) -> String {
    let ingress = ingress
        .iter()
        .map(|name| format!("\"{name}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let (dnat, guard) = (dnat_chain(tag), guard_chain(tag));
    let mut lines = vec![
        format!("add table inet {TABLE_NAME}"),
        format!("add table ip {NAT_TABLE_NAME}"),
        format!(
            "add chain ip {NAT_TABLE_NAME} {dnat} {{ type nat hook prerouting priority -101 ; policy accept ; }}"
        ),
        format!("flush chain ip {NAT_TABLE_NAME} {dnat}"),
        format!(
            "add chain inet {TABLE_NAME} {guard} {{ type filter hook input priority -9 ; policy accept ; }}"
        ),
        format!("flush chain inet {TABLE_NAME} {guard}"),
    ];
    for service in services {
        let vip = service.vip;
        for listener in &service.listeners {
            lines.extend(listener_rules(&dnat, &ingress, vip, listener));
        }
        lines.push(format!(
            "add rule inet {TABLE_NAME} {guard} ip daddr {vip} drop"
        ));
    }
    lines.join("\n")
}

fn listener_rules(chain: &str, ingress: &str, vip: Ipv4Addr, listener: &Listener) -> Vec<String> {
    let total = listener.backends.len();
    listener
        .backends
        .iter()
        .enumerate()
        .map(|(index, backend)| {
            format!(
                "add rule ip {NAT_TABLE_NAME} {chain} iifname {{ {ingress} }} ip daddr {vip} tcp dport {} numgen random mod {} == 0 dnat to {backend}:{}",
                listener.port,
                total - index,
                listener.target_port
            )
        })
        .collect()
}

pub fn removal_script(tag: &str) -> String {
    let (dnat, guard) = (dnat_chain(tag), guard_chain(tag));
    [
        script(tag, &[], &[]),
        format!("delete chain ip {NAT_TABLE_NAME} {dnat}"),
        format!("delete chain inet {TABLE_NAME} {guard}"),
    ]
    .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn service(backends: &[[u8; 4]]) -> VirtualService {
        VirtualService {
            vip: Ipv4Addr::new(10, 20, 0, 254),
            listeners: vec![Listener {
                port: 80,
                target_port: 8080,
                backends: backends.iter().copied().map(Ipv4Addr::from).collect(),
            }],
        }
    }

    fn dnat_rules(script: &str) -> Vec<&str> {
        script
            .lines()
            .filter(|line| line.contains("dnat to"))
            .collect()
    }

    #[test]
    fn each_backend_gets_an_equal_share_and_the_last_one_catches_the_rest() {
        let rendered = script(
            "a",
            &["csfxrg1".to_string()],
            &[service(&[[10, 20, 0, 3], [10, 20, 0, 4], [10, 20, 0, 5]])],
        );
        let rules = dnat_rules(&rendered);

        assert_eq!(rules.len(), 3);
        assert!(rules[0].contains("mod 3 == 0 dnat to 10.20.0.3:8080"));
        assert!(rules[1].contains("mod 2 == 0 dnat to 10.20.0.4:8080"));
        assert!(rules[2].contains("mod 1 == 0 dnat to 10.20.0.5:8080"));
        assert!(rules
            .iter()
            .all(|rule| rule.contains("iifname { \"csfxrg1\"")));
    }

    #[test]
    fn a_vip_without_backends_forwards_nothing_and_stays_closed() {
        let rendered = script("a", &["csfxrg1".to_string()], &[service(&[])]);

        assert!(dnat_rules(&rendered).is_empty());
        assert!(rendered.contains("svcguard_a ip daddr 10.20.0.254 drop"));
    }

    #[test]
    fn removal_deletes_both_chains() {
        let rendered = removal_script("a");

        assert!(rendered.contains("delete chain ip csfx_nat svc_a"));
        assert!(rendered.contains("delete chain inet csfx svcguard_a"));
    }
}

#[cfg(test)]
mod lab;
