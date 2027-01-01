use anyhow::{Context, Result};
use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;
use tracing::{info, warn};

use super::jailer::{discard_jail, find_live_jailer_pid};
use super::{
    jailer_vm_root_dir, FirecrackerRuntime, VmHandle, VmSidecarMetadata, METRICS_FILE_NAME,
    TAP_PREFIX,
};
use crate::{cmd, functions, vm_host};

impl FirecrackerRuntime {
    pub(super) async fn recover_from(&self, base_dir: &Path) -> Result<Vec<(String, String)>> {
        let mut entries = match tokio::fs::read_dir(base_dir).await {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e).context("Failed to read jailer base directory"),
        };

        let mut recovered = Vec::new();

        while let Some(entry) = entries
            .next_entry()
            .await
            .context("Failed to read jailer base directory entry")?
        {
            let chroot_dir = entry.path();
            let Some(jailer_id) = entry.file_name().to_str().map(str::to_string) else {
                continue;
            };

            let sidecar = vm_host::read_sidecar::<VmSidecarMetadata>(&chroot_dir).await;
            let jailer_pid = find_live_jailer_pid(&jailer_id).await;
            let (Some(sidecar), Some(jailer_pid)) = (sidecar, jailer_pid) else {
                if let Err(e) = discard_jail(&chroot_dir).await {
                    warn!(jailer_id = %jailer_id, error = %e, "Failed to discard an unfinished or dead microvm");
                }
                continue;
            };
            let workload_id = sidecar.workload_id.clone();

            let metrics_path = jailer_vm_root_dir(&chroot_dir, &jailer_id).join(METRICS_FILE_NAME);
            let handle = VmHandle {
                workload_id: workload_id.clone(),
                jailer_pid,
                metrics_path,
                chroot_dir,
                tap_device: sidecar.tap_device,
                vsock_cid: sidecar.vsock_cid,
                resource_group_id: sidecar.resource_group_id,
                previous_cpu_sample: Arc::default(),
            };

            self.handles
                .lock()
                .await
                .insert(workload_id.clone(), handle);

            recovered.push((workload_id.clone(), workload_id));
        }

        Ok(recovered)
    }

    pub(super) async fn remove_orphaned_taps(&self) {
        let used: HashSet<String> = self
            .handles
            .lock()
            .await
            .values()
            .map(|handle| handle.tap_device.clone())
            .collect();
        for tap_device in orphaned_taps(cmd::existing_links(), &used) {
            match vm_host::remove_tap(&tap_device).await {
                Ok(()) => info!(tap_device = %tap_device, "Removed orphaned tap device"),
                Err(e) => {
                    warn!(tap_device = %tap_device, error = %e, "Failed to remove orphaned tap device");
                }
            }
        }
    }
}

fn orphaned_taps(links: HashSet<String>, used: &HashSet<String>) -> Vec<String> {
    links
        .into_iter()
        .filter(|link| {
            link.strip_prefix(TAP_PREFIX)
                .or_else(|| link.strip_prefix(functions::network::TAP_PREFIX))
                .is_some_and(|cid| cid.parse::<u32>().is_ok())
        })
        .filter(|link| !used.contains(link))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::tests::{runtime, temp_dir};
    use super::*;
    use crate::testing::FakeTools;

    #[tokio::test]
    async fn a_jail_without_metadata_is_stopped_before_it_is_removed() {
        let runtime = runtime();
        let base = temp_dir();
        std::fs::create_dir_all(base.join("unfinished")).unwrap();
        let tools = FakeTools::install(&[("systemctl", "exit 0")]);

        assert!(runtime.recover_from(&base).await.unwrap().is_empty());

        assert!(tools
            .calls("systemctl")
            .contains(&"stop csfx-vmm-firecracker@unfinished".to_string()));
        assert!(!base.join("unfinished").exists());
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[tokio::test]
    async fn a_jail_whose_unit_cannot_be_stopped_is_kept() {
        let runtime = runtime();
        let base = temp_dir();
        std::fs::create_dir_all(base.join("stuck")).unwrap();
        let _tools = FakeTools::install(&[("systemctl", "echo denied >&2; exit 1")]);

        assert!(runtime.recover_from(&base).await.unwrap().is_empty());

        assert!(base.join("stuck").exists());
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn only_unused_microvm_taps_are_orphaned() {
        let links = [
            "fctap1000",
            "fctap1001",
            "fcfn1002",
            "fctapx",
            "qtap1",
            "eth0",
        ];
        let used = HashSet::from(["fctap1000".to_string()]);

        let mut orphans = orphaned_taps(links.map(String::from).into(), &used);
        orphans.sort();

        assert_eq!(orphans, ["fcfn1002", "fctap1001"]);
    }
}
