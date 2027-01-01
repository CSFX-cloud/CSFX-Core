use anyhow::{Context, Result};
use std::collections::HashMap;
use std::path::PathBuf;
use tokio::fs;
use tokio::process::{Child, Command};
use tokio::sync::Mutex;
use tracing::{info, warn};

use crate::spec::{cidr_host_count, nth_host_ip, second_host_ip};

const DHCP_DIR: &str = "/var/lib/csfx-agent/dhcp";
const FIRST_GUEST_OFFSET: u32 = 3;

pub fn mac_address_for_workload(workload_id: &str) -> String {
    const FNV_OFFSET_BASIS: u64 = 0xcbf29ce484222325;
    const FNV_PRIME: u64 = 0x100000001b3;

    let mut hash = FNV_OFFSET_BASIS;
    for byte in workload_id.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(FNV_PRIME);
    }

    let bytes = hash.to_be_bytes();
    format!(
        "52:54:{:02x}:{:02x}:{:02x}:{:02x}",
        bytes[2], bytes[3], bytes[4], bytes[5]
    )
}

pub struct RgDhcpSupervisor {
    dir: PathBuf,
    processes: Mutex<HashMap<String, Child>>,
}

impl Default for RgDhcpSupervisor {
    fn default() -> Self {
        Self::new(DHCP_DIR)
    }
}

impl RgDhcpSupervisor {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: dir.into(),
            processes: Mutex::new(HashMap::new()),
        }
    }

    fn leases_file(&self, resource_group_id: &str) -> PathBuf {
        self.dir.join(format!("{resource_group_id}.leases"))
    }

    fn hosts_dir(&self, resource_group_id: &str) -> PathBuf {
        self.dir.join(format!("{resource_group_id}.hosts.d"))
    }

    fn pid_file(&self, resource_group_id: &str) -> PathBuf {
        self.dir.join(format!("{resource_group_id}.pid"))
    }

    pub async fn reserve(
        &self,
        resource_group_id: &str,
        cidr: &str,
        bridge_iface: &str,
        workload_id: &str,
        addresses: &[(String, String)],
    ) -> Result<()> {
        let hosts_dir = self.hosts_dir(resource_group_id);
        fs::create_dir_all(&hosts_dir)
            .await
            .context("Failed to create dhcp hosts directory")?;

        let contents: String = addresses
            .iter()
            .map(|(mac_address, guest_ip)| format!("{mac_address},{guest_ip}\n"))
            .collect();
        let hosts_file = hosts_dir.join(workload_id);
        if fs::read_to_string(&hosts_file).await.ok().as_ref() != Some(&contents) {
            fs::write(&hosts_file, contents)
                .await
                .context("Failed to write dhcp hosts file")?;
        }

        self.ensure_running(resource_group_id, cidr, bridge_iface)
            .await
    }

    pub async fn remove_reservation(&self, resource_group_id: &str, workload_id: &str) {
        let hosts_file = self.hosts_dir(resource_group_id).join(workload_id);
        match fs::remove_file(&hosts_file).await {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                warn!(resource_group_id = %resource_group_id, workload_id = %workload_id, error = %e, "Failed to remove dhcp hosts file");
            }
            _ => {}
        }
    }

    async fn ensure_running(
        &self,
        resource_group_id: &str,
        cidr: &str,
        bridge_iface: &str,
    ) -> Result<()> {
        let mut processes = self.processes.lock().await;
        if let Some(child) = processes.get_mut(resource_group_id) {
            if is_alive(child).await {
                return Ok(());
            }
            info!(resource_group_id = %resource_group_id, "Resource group dhcp process exited, respawning");
        }

        let (range_start, range_end) =
            dhcp_range(cidr).with_context(|| format!("invalid resource group cidr {}", cidr))?;
        let gateway = second_host_ip(cidr)
            .with_context(|| format!("invalid resource group cidr {}", cidr))?;

        let child = Command::new("dnsmasq")
            .args(self.dnsmasq_args(
                resource_group_id,
                bridge_iface,
                (&range_start, &range_end),
                &gateway,
            ))
            .kill_on_drop(true)
            .spawn()
            .context("Failed to spawn dnsmasq process")?;

        info!(resource_group_id = %resource_group_id, bridge_iface = %bridge_iface, "Resource group dhcp process started");

        processes.insert(resource_group_id.to_string(), child);

        Ok(())
    }

    pub async fn check_liveness(&self) {
        let mut processes = self.processes.lock().await;
        let mut dead = Vec::new();

        for (resource_group_id, child) in processes.iter_mut() {
            if !is_alive(child).await {
                dead.push(resource_group_id.clone());
            }
        }

        for resource_group_id in dead {
            warn!(resource_group_id = %resource_group_id, "Resource group dhcp process died, will respawn on next reconcile");
            processes.remove(&resource_group_id);
        }
    }

    pub async fn stop(&self, resource_group_id: &str) {
        let mut processes = self.processes.lock().await;
        if let Some(mut child) = processes.remove(resource_group_id) {
            let _ = child.kill().await;
        }

        let _ = fs::remove_dir_all(self.hosts_dir(resource_group_id)).await;
        let _ = fs::remove_file(self.leases_file(resource_group_id)).await;
        let _ = fs::remove_file(self.pid_file(resource_group_id)).await;
    }

    fn dnsmasq_args(
        &self,
        resource_group_id: &str,
        bridge_iface: &str,
        (range_start, range_end): (&str, &str),
        gateway: &str,
    ) -> Vec<String> {
        vec![
            "--keep-in-foreground".to_string(),
            "--no-daemon".to_string(),
            "--port=0".to_string(),
            "--no-resolv".to_string(),
            "--no-hosts".to_string(),
            format!("--interface={}", bridge_iface),
            "--bind-interfaces".to_string(),
            format!("--dhcp-range={},{},12h", range_start, range_end),
            format!("--dhcp-option=option:router,{}", gateway),
            format!("--dhcp-option=option:dns-server,{}", gateway),
            format!(
                "--dhcp-hostsdir={}",
                self.hosts_dir(resource_group_id).display()
            ),
            format!(
                "--dhcp-leasefile={}",
                self.leases_file(resource_group_id).display()
            ),
            format!("--pid-file={}", self.pid_file(resource_group_id).display()),
        ]
    }
}

fn dhcp_range(cidr: &str) -> Option<(String, String)> {
    let host_count = cidr_host_count(cidr)?;
    let usable_hosts = host_count.saturating_sub(FIRST_GUEST_OFFSET + 1);
    let start = nth_host_ip(cidr, FIRST_GUEST_OFFSET)?;
    let end = nth_host_ip(cidr, FIRST_GUEST_OFFSET + usable_hosts.saturating_sub(1))?;
    Some((start, end))
}

async fn is_alive(child: &mut Child) -> bool {
    matches!(child.try_wait(), Ok(None))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::FakeTools;

    #[test]
    fn mac_address_is_deterministic() {
        let a = mac_address_for_workload("workload-1");
        let b = mac_address_for_workload("workload-1");
        let c = mac_address_for_workload("workload-2");

        assert_eq!(a, b);
        assert_ne!(a, c);
        assert!(a.starts_with("52:54:"));
    }

    #[test]
    fn dhcp_range_skips_gateway_and_broadcast() {
        let (start, end) = dhcp_range("10.0.0.0/24").unwrap();
        assert_eq!(start, "10.0.0.3");
        assert_eq!(end, "10.0.0.254");
        assert!(dhcp_range("garbage").is_none());
    }

    const LONG_RUNNING: &str = "exec sleep 30";

    fn addresses(mac: &str, ip: &str) -> Vec<(String, String)> {
        vec![(mac.to_string(), ip.to_string())]
    }

    fn supervisor() -> RgDhcpSupervisor {
        let dir = std::env::temp_dir().join(format!("csfx-dhcp-{}", uuid::Uuid::new_v4()));
        RgDhcpSupervisor::new(dir)
    }

    async fn reserve(supervisor: &RgDhcpSupervisor, workload_id: &str, mac: &str, ip: &str) {
        supervisor
            .reserve("rg", "10.0.0.0/24", "br0", workload_id, &addresses(mac, ip))
            .await
            .unwrap();
    }

    fn reserved(supervisor: &RgDhcpSupervisor, workload_id: &str) -> Option<String> {
        std::fs::read_to_string(supervisor.hosts_dir("rg").join(workload_id)).ok()
    }

    #[tokio::test]
    async fn a_second_vm_is_reserved_next_to_the_running_dnsmasq() {
        let _tools = FakeTools::install(&[("dnsmasq", LONG_RUNNING)]);
        let supervisor = supervisor();

        reserve(&supervisor, "w1", "52:54:00:00:00:01", "10.0.0.3").await;
        let first = supervisor.processes.lock().await["rg"].id();
        reserve(&supervisor, "w2", "52:54:00:00:00:02", "10.0.0.4").await;

        assert_eq!(supervisor.processes.lock().await["rg"].id(), first);
        assert_eq!(
            reserved(&supervisor, "w1").unwrap(),
            "52:54:00:00:00:01,10.0.0.3\n"
        );
        assert_eq!(
            reserved(&supervisor, "w2").unwrap(),
            "52:54:00:00:00:02,10.0.0.4\n"
        );

        supervisor.remove_reservation("rg", "w1").await;
        assert!(reserved(&supervisor, "w1").is_none());
        supervisor.stop("rg").await;
        assert!(!supervisor.hosts_dir("rg").exists());
        std::fs::remove_dir_all(&supervisor.dir).unwrap();
    }

    #[tokio::test]
    async fn reservations_survive_an_agent_restart() {
        let _tools = FakeTools::install(&[("dnsmasq", LONG_RUNNING)]);
        let before = supervisor();
        reserve(&before, "w1", "52:54:00:00:00:01", "10.0.0.3").await;

        let after = RgDhcpSupervisor::new(before.dir.clone());
        reserve(&after, "w2", "52:54:00:00:00:02", "10.0.0.4").await;

        assert!(reserved(&after, "w1").is_some());
        assert!(after.processes.lock().await.contains_key("rg"));
        std::fs::remove_dir_all(&after.dir).unwrap();
    }

    #[tokio::test]
    async fn liveness_check_and_stop_on_empty_supervisor_are_noops() {
        let supervisor = RgDhcpSupervisor::default();
        supervisor.check_liveness().await;
        assert!(supervisor.processes.lock().await.is_empty());
    }

    #[test]
    fn dnsmasq_hands_out_the_gateway_as_router_and_dns_server() {
        let args = RgDhcpSupervisor::new("/dhcp").dnsmasq_args(
            "rg",
            "br0",
            ("10.0.0.3", "10.0.0.254"),
            "10.0.0.2",
        );

        assert!(args.contains(&"--dhcp-option=option:router,10.0.0.2".to_string()));
        assert!(args.contains(&"--dhcp-option=option:dns-server,10.0.0.2".to_string()));
        assert!(args.contains(&"--interface=br0".to_string()));
        assert!(args.contains(&"--dhcp-hostsdir=/dhcp/rg.hosts.d".to_string()));
        assert!(args.contains(&"--dhcp-leasefile=/dhcp/rg.leases".to_string()));
    }
}
