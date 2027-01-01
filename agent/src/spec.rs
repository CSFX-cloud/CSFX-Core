use crate::cidr::Cidr;
use csfx_agent_api::functions::FunctionRuntime;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PortProtocol {
    #[default]
    Tcp,
    Udp,
}

impl PortProtocol {
    pub fn as_str(self) -> &'static str {
        match self {
            PortProtocol::Tcp => "tcp",
            PortProtocol::Udp => "udp",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PortMapping {
    pub container_port: u16,
    pub protocol: Option<PortProtocol>,
    pub rg_port: Option<u16>,
    pub node_port: Option<u16>,
}

#[derive(Debug, Clone)]
pub struct VolumeMount {
    pub volume_id: String,
    pub mount_path: String,
    pub device_path: String,
}

#[derive(Debug, Clone)]
pub struct WorkloadSpec {
    pub workload_id: String,
    pub image: String,
    pub cpu_millicores: i32,
    pub cpu_limit_millicores: i32,
    pub memory_bytes: i64,
    pub memory_limit_bytes: i64,
    pub env_vars: Option<HashMap<String, String>>,
    pub ports: Option<Vec<PortMapping>>,
    pub volume_mounts: Option<Vec<VolumeMount>>,
    pub resource_group_id: Option<String>,
    pub resource_group_cidr: Option<String>,
    pub guest_ip: Option<String>,
    pub vm_spec: Option<VmSpec>,
    pub function: Option<FunctionBoot>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FunctionBoot {
    pub runtime: FunctionRuntime,
    pub port: u16,
}

const MIN_CPU_MILLICORES: i32 = 100;
pub(crate) const CPU_PERIOD_MICROS: i64 = 100_000;
const MILLICORES_PER_CORE: f64 = 1000.0;
const MILLICORES_PER_PERCENT: i32 = 10;
const MAX_CPU_WEIGHT: i32 = 10_000;

impl WorkloadSpec {
    pub fn vcpu_count(&self) -> i64 {
        (self.cpu_limit_millicores.max(MIN_CPU_MILLICORES) as f64 / MILLICORES_PER_CORE).ceil()
            as i64
    }

    pub fn cpu_weight(&self) -> i32 {
        (self.cpu_millicores / MILLICORES_PER_PERCENT).clamp(1, MAX_CPU_WEIGHT)
    }

    pub fn cpu_quota_micros(&self) -> i64 {
        self.cpu_limit_millicores.max(MIN_CPU_MILLICORES) as i64 * CPU_PERIOD_MICROS / 1000
    }

    pub fn cpu_quota_percent(&self) -> i32 {
        self.cpu_limit_millicores.max(MIN_CPU_MILLICORES) / MILLICORES_PER_PERCENT
    }

    pub fn balloon_bytes(&self) -> i64 {
        (self.memory_limit_bytes - self.memory_bytes).max(0)
    }
}

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct VmConfig {
    #[serde(default)]
    pub architecture: Option<String>,
    #[serde(default)]
    pub nic_model: Option<String>,
    #[serde(default)]
    pub extra_nics: Vec<ExtraNic>,
    #[serde(default)]
    pub iso_sha256: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ExtraNic {
    #[serde(default)]
    pub ip: Option<String>,
}

#[derive(Debug, Clone)]
pub struct VmSpec {
    pub boot_disk_path: String,
    pub boot_disk_size_bytes: i64,
    pub iso_url: Option<String>,
    pub iso_from_bucket: bool,
    pub config: VmConfig,
}

pub fn second_host_ip(cidr: &str) -> Option<String> {
    nth_host_ip(cidr, 2)
}

pub fn nth_host_ip(cidr: &str, offset: u32) -> Option<String> {
    Some(Cidr::parse(cidr)?.nth_host(offset)?.to_string())
}

pub fn cidr_prefix(cidr: &str) -> String {
    Cidr::parse(cidr).map_or(24, Cidr::prefix).to_string()
}

pub fn cidr_host_count(cidr: &str) -> Option<u32> {
    Some(Cidr::parse(cidr)?.host_count())
}

pub fn fnv1a32(input: &str) -> u32 {
    const OFFSET_BASIS: u32 = 0x811c9dc5;
    const PRIME: u32 = 0x01000193;

    input.bytes().fold(OFFSET_BASIS, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(PRIME)
    })
}

pub const WG_PORT_START: u16 = 49152;
pub const WG_PORT_END: u16 = 65535;

pub fn rg_wireguard_port(resource_group_id: &str) -> u16 {
    WG_PORT_START + (fnv1a32(resource_group_id) % (WG_PORT_END - WG_PORT_START) as u32) as u16
}

pub fn rg_bridge_iface_name(resource_group_id: &str) -> String {
    format!("csfxrg{:08x}", fnv1a32(resource_group_id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn port_protocol_rejects_anything_but_tcp_and_udp() {
        for hostile in [
            "tcp; flush ruleset",
            "tcp\ndport 1 accept",
            "TCP",
            "",
            "sctp",
        ] {
            let json = serde_json::json!({ "container_port": 80, "protocol": hostile });
            assert!(serde_json::from_value::<PortMapping>(json).is_err());
        }
        let json = serde_json::json!({ "container_port": 80, "protocol": "udp" });
        let mapping = serde_json::from_value::<PortMapping>(json).unwrap();
        assert_eq!(mapping.protocol, Some(PortProtocol::Udp));
    }

    const MIB: i64 = 1024 * 1024;

    fn spec(cpu: i32, cpu_limit: i32, memory_mib: i64, memory_limit_mib: i64) -> WorkloadSpec {
        WorkloadSpec {
            workload_id: "w".to_string(),
            image: "i".to_string(),
            cpu_millicores: cpu,
            cpu_limit_millicores: cpu_limit,
            memory_bytes: memory_mib * MIB,
            memory_limit_bytes: memory_limit_mib * MIB,
            env_vars: None,
            ports: None,
            volume_mounts: None,
            resource_group_id: None,
            resource_group_cidr: None,
            guest_ip: None,
            vm_spec: None,
            function: None,
        }
    }

    #[test]
    fn fixed_workload_is_capped_at_its_request_without_balloon() {
        let fixed = spec(1000, 1000, 512, 512);
        assert_eq!(fixed.vcpu_count(), 1);
        assert_eq!(fixed.cpu_weight(), 100);
        assert_eq!(fixed.cpu_quota_micros(), 100_000);
        assert_eq!(fixed.cpu_quota_percent(), 100);
        assert_eq!(fixed.balloon_bytes(), 0);
    }

    #[test]
    fn burstable_workload_gets_limit_sized_vm_and_request_sized_weight() {
        let burst = spec(500, 2500, 256, 1024);
        assert_eq!(burst.vcpu_count(), 3);
        assert_eq!(burst.cpu_weight(), 50);
        assert_eq!(burst.cpu_quota_micros(), 250_000);
        assert_eq!(burst.balloon_bytes(), 768 * MIB);
    }

    #[test]
    fn best_effort_workload_keeps_minimum_weight_and_quota() {
        let idle = spec(0, 0, 0, 0);
        assert_eq!(idle.cpu_weight(), 1);
        assert_eq!(idle.vcpu_count(), 1);
        assert_eq!(idle.cpu_quota_micros(), 10_000);
    }

    #[test]
    fn host_addresses_are_offsets_from_the_network_address() {
        assert_eq!(nth_host_ip("10.1.0.0/24", 3).as_deref(), Some("10.1.0.3"));
        assert_eq!(second_host_ip("10.1.0.0/24").as_deref(), Some("10.1.0.2"));
        assert_eq!(nth_host_ip("10.1.0.255/16", 1).as_deref(), Some("10.1.1.0"));
        assert!(nth_host_ip("10.1.0.0", 1).is_none());
        assert!(nth_host_ip("10.1.0/24", 1).is_none());
    }

    #[test]
    fn host_count_follows_the_prefix_length() {
        assert_eq!(cidr_host_count("10.0.0.0/24"), Some(256));
        assert_eq!(cidr_host_count("10.0.0.0/32"), Some(1));
        assert_eq!(cidr_host_count("10.0.0.0/33"), None);
        assert_eq!(cidr_host_count("10.0.0.0"), None);
        assert_eq!(cidr_host_count("10.0.0.0/x"), None);
    }

    #[test]
    fn fnv1a32_matches_the_reference_vectors() {
        assert_eq!(fnv1a32(""), 0x811c9dc5);
        assert_eq!(fnv1a32("a"), 0xe40c292c);
        assert_eq!(fnv1a32("foobar"), 0xbf9cf968);
    }

    #[test]
    fn resource_group_names_are_deterministic() {
        assert_eq!(rg_bridge_iface_name("abc"), rg_bridge_iface_name("abc"));
        assert_ne!(rg_bridge_iface_name("abc"), rg_bridge_iface_name("abd"));
        assert!(rg_bridge_iface_name("abc").starts_with("csfxrg"));
        assert!(rg_bridge_iface_name("abc").len() <= 15);
        let port = rg_wireguard_port("abc");
        assert!((49152..65535).contains(&port));
        assert_eq!(port, rg_wireguard_port("abc"));
    }

    #[test]
    fn cpu_quota_percent_uses_the_limit() {
        assert_eq!(spec(500, 2500, 1, 1).cpu_quota_percent(), 250);
        assert_eq!(spec(500, 2500, 1, 1).cpu_quota_micros(), 250_000);
    }
}
