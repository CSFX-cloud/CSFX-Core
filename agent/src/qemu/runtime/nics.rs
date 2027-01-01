use crate::guest_guard::GuestSource;
use anyhow::{Context, Result};
use std::path::Path;
use tracing::warn;

use super::{short_id, QemuRuntime, TAP_DEVICE_PREFIX};
use crate::rg_dhcp::mac_address_for_workload;
use crate::spec::{rg_bridge_iface_name, ExtraNic, WorkloadSpec};
use crate::vm_host;

const EXTRA_TAP_PREFIX: &str = "qtx";
const SYS_CLASS_NET: &str = "/sys/class/net";

pub(super) struct GuestNic {
    pub tap_device: String,
    pub mac_address: String,
    pub ip: Option<String>,
}

pub(super) fn tap_device_name(workload_id: &str, index: usize) -> String {
    match index {
        0 => format!("{TAP_DEVICE_PREFIX}{}", short_id(workload_id)),
        _ => format!("{EXTRA_TAP_PREFIX}{index}{}", short_id(workload_id)),
    }
}

fn mac_address_for_nic(workload_id: &str, index: usize) -> String {
    match index {
        0 => mac_address_for_workload(workload_id),
        _ => mac_address_for_workload(&format!("{workload_id}/{index}")),
    }
}

fn guest_nics(
    workload_id: &str,
    primary_ip: Option<String>,
    extra_nics: &[ExtraNic],
) -> Vec<GuestNic> {
    std::iter::once(primary_ip)
        .chain(extra_nics.iter().map(|nic| nic.ip.clone()))
        .enumerate()
        .map(|(index, ip)| GuestNic {
            tap_device: tap_device_name(workload_id, index),
            mac_address: mac_address_for_nic(workload_id, index),
            ip,
        })
        .collect()
}

pub(super) fn tap_devices(workload_id: &str, extra_nic_count: usize) -> Vec<String> {
    (0..=extra_nic_count)
        .map(|index| tap_device_name(workload_id, index))
        .collect()
}

async fn read_tap_counter(base: &Path, tap_device: &str, counter: &str) -> Option<i64> {
    let path = base.join(tap_device).join("statistics").join(counter);
    tokio::fs::read_to_string(path)
        .await
        .ok()?
        .trim()
        .parse()
        .ok()
}

async fn tap_bytes_in(base: &Path, tap_devices: &[String]) -> Option<(i64, i64)> {
    let mut received = 0;
    let mut sent = 0;
    for tap_device in tap_devices {
        sent += read_tap_counter(base, tap_device, "rx_bytes").await?;
        received += read_tap_counter(base, tap_device, "tx_bytes").await?;
    }
    Some((received, sent))
}

pub(super) async fn read_tap_bytes(tap_devices: &[String]) -> Option<(i64, i64)> {
    tap_bytes_in(Path::new(SYS_CLASS_NET), tap_devices).await
}

pub(super) async fn remove_taps(workload_id: &str, tap_devices: &[String]) {
    for tap_device in tap_devices {
        if let Err(e) = vm_host::remove_tap(tap_device).await {
            warn!(workload_id = %workload_id, tap_device = %tap_device, error = %e, "Failed to remove tap device");
        }
    }
}

async fn create_taps(
    workload_id: &str,
    nics: &[GuestNic],
    bridge: Option<&str>,
    vm_uid: u32,
) -> Result<()> {
    let mut created = Vec::with_capacity(nics.len());
    for nic in nics {
        let source = GuestSource {
            mac_address: nic.mac_address.clone(),
            ip: nic.ip.clone(),
        };
        if let Err(e) = vm_host::create_tap(&nic.tap_device, bridge, vm_uid, Some(&source)).await {
            remove_taps(workload_id, &created).await;
            return Err(e);
        }
        created.push(nic.tap_device.clone());
    }
    Ok(())
}

impl QemuRuntime {
    pub(super) async fn attach_networks(
        &self,
        spec: &WorkloadSpec,
        extra_nics: &[ExtraNic],
        bridge_iface: Option<&str>,
        vm_uid: u32,
    ) -> Result<Vec<GuestNic>> {
        let group = spec.resource_group_id.as_deref();
        let cidr = spec.resource_group_cidr.as_deref();
        let primary_ip = match (group, cidr) {
            (Some(group), Some(cidr)) => Some(
                crate::rg_ipam::allocate(group, cidr, &spec.workload_id, spec.guest_ip.as_deref())
                    .await?,
            ),
            _ => None,
        };
        let nics = guest_nics(&spec.workload_id, primary_ip, extra_nics);

        if let (Some(group), Some(cidr), Some(bridge)) = (group, cidr, bridge_iface) {
            self.reserve_addresses(&spec.workload_id, group, cidr, bridge, &nics)
                .await?;
        }
        create_taps(&spec.workload_id, &nics, bridge_iface, vm_uid).await?;
        Ok(nics)
    }

    pub async fn ensure_guest_dhcp(
        &self,
        workload_id: &str,
        group: &str,
        cidr: &str,
        guest_ip: Option<&str>,
        extra_nics: &[ExtraNic],
    ) -> Result<()> {
        if !self.handles.lock().await.contains_key(workload_id) {
            return Ok(());
        }
        let primary_ip = crate::rg_ipam::allocate(group, cidr, workload_id, guest_ip).await?;
        let nics = guest_nics(workload_id, Some(primary_ip), extra_nics);
        let bridge = rg_bridge_iface_name(group);
        self.reserve_addresses(workload_id, group, cidr, &bridge, &nics)
            .await
    }

    async fn reserve_addresses(
        &self,
        workload_id: &str,
        group: &str,
        cidr: &str,
        bridge: &str,
        nics: &[GuestNic],
    ) -> Result<()> {
        let mut addresses = Vec::with_capacity(nics.len());
        for (index, nic) in nics.iter().enumerate() {
            let ip = nic
                .ip
                .as_deref()
                .with_context(|| format!("network interface {index} has no assigned address"))?;
            if index > 0 {
                crate::rg_ipam::claim(group, workload_id, ip).await?;
            }
            addresses.push((nic.mac_address.clone(), ip.to_string()));
        }
        self.dhcp_supervisor
            .reserve(group, cidr, bridge, workload_id, &addresses)
            .await
            .context("Failed to register resource group dhcp reservation")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tap_names_are_distinct_and_fit_linux_interface_limits() {
        let id = "12345678-1234-1234-1234-123456789abc";
        let names = tap_devices(id, 3);
        assert_eq!(names[0], "qtap12345678123");
        assert_eq!(names[1], "qtx112345678123");
        assert!(names.iter().all(|name| name.len() == 15));
        assert_eq!(
            names.iter().collect::<std::collections::HashSet<_>>().len(),
            4
        );
    }

    #[test]
    fn nics_get_their_own_mac_and_keep_the_primary_one() {
        let extras = [ExtraNic {
            ip: Some("10.0.0.9".to_string()),
        }];
        let nics = guest_nics("w", Some("10.0.0.3".to_string()), &extras);
        assert_eq!(nics[0].mac_address, mac_address_for_workload("w"));
        assert_ne!(nics[1].mac_address, nics[0].mac_address);
        assert_eq!(nics[1].ip.as_deref(), Some("10.0.0.9"));
    }

    #[tokio::test]
    async fn tap_counters_are_summed_from_the_guest_point_of_view() {
        let base = std::env::temp_dir().join(format!("csfx-tap-test-{}", uuid::Uuid::new_v4()));
        for (tap, rx, tx) in [("a", 5, 7), ("b", 1, 2)] {
            let stats = base.join(tap).join("statistics");
            std::fs::create_dir_all(&stats).unwrap();
            std::fs::write(stats.join("rx_bytes"), format!("{rx}\n")).unwrap();
            std::fs::write(stats.join("tx_bytes"), format!("{tx}\n")).unwrap();
        }
        let taps = ["a".to_string(), "b".to_string()];
        assert_eq!(tap_bytes_in(&base, &taps).await, Some((9, 6)));
        assert_eq!(tap_bytes_in(&base, &["missing".to_string()]).await, None);
        std::fs::remove_dir_all(&base).unwrap();
    }
}
