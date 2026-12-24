use anyhow::{Context, Result};
use oci_spec::runtime::{
    Capability, LinuxCapabilities, LinuxCapabilitiesBuilder, LinuxDevice, LinuxDeviceBuilder,
    LinuxDeviceType, LinuxNamespaceType, Mount, MountBuilder, Spec,
};
use std::collections::{HashMap, HashSet};

const PROFILE_VARIABLE: &str = "CSFX_GUEST_PROFILE";
const NODE_PROFILE: &str = "node";
const SHARED_PROPAGATION: &str = "shared";
const HOST_TREE: &str = "/sys";
const KERNEL_LOG_DEVICE: &str = "/dev/kmsg";
const MEMORY_DEVICE_MAJOR: i64 = 1;
const KERNEL_LOG_MINOR: i64 = 11;
const NODE_CAPABILITIES: [Capability; 41] = [
    Capability::AuditControl,
    Capability::AuditRead,
    Capability::AuditWrite,
    Capability::BlockSuspend,
    Capability::Bpf,
    Capability::CheckpointRestore,
    Capability::Chown,
    Capability::DacOverride,
    Capability::DacReadSearch,
    Capability::Fowner,
    Capability::Fsetid,
    Capability::IpcLock,
    Capability::IpcOwner,
    Capability::Kill,
    Capability::Lease,
    Capability::LinuxImmutable,
    Capability::MacAdmin,
    Capability::MacOverride,
    Capability::Mknod,
    Capability::NetAdmin,
    Capability::NetBindService,
    Capability::NetBroadcast,
    Capability::NetRaw,
    Capability::Perfmon,
    Capability::Setfcap,
    Capability::Setgid,
    Capability::Setpcap,
    Capability::Setuid,
    Capability::SysAdmin,
    Capability::SysBoot,
    Capability::SysChroot,
    Capability::SysModule,
    Capability::SysNice,
    Capability::SysPacct,
    Capability::SysPtrace,
    Capability::SysRawio,
    Capability::SysResource,
    Capability::SysTime,
    Capability::SysTtyConfig,
    Capability::Syslog,
    Capability::WakeAlarm,
];

pub(crate) fn is_node(env: &HashMap<String, String>) -> bool {
    env.get(PROFILE_VARIABLE)
        .is_some_and(|profile| profile == NODE_PROFILE)
}

fn all_capabilities() -> Result<LinuxCapabilities> {
    let set: HashSet<Capability> = NODE_CAPABILITIES.into_iter().collect();
    LinuxCapabilitiesBuilder::default()
        .bounding(set.clone())
        .effective(set.clone())
        .permitted(set.clone())
        .inheritable(set.clone())
        .ambient(set)
        .build()
        .context("Failed to build node capabilities")
}

fn node_mounts(mounts: Vec<Mount>) -> Result<Vec<Mount>> {
    let mut kept: Vec<Mount> = mounts
        .into_iter()
        .filter(|mount| !mount.destination().starts_with(HOST_TREE))
        .collect();
    let system = MountBuilder::default()
        .destination(HOST_TREE)
        .source(HOST_TREE)
        .typ("bind")
        .options(vec!["rbind".to_string(), "rw".to_string()])
        .build()
        .context("Failed to build the system mount")?;
    kept.push(system);
    Ok(kept)
}

fn kernel_log() -> Result<LinuxDevice> {
    LinuxDeviceBuilder::default()
        .path(KERNEL_LOG_DEVICE)
        .typ(LinuxDeviceType::C)
        .major(MEMORY_DEVICE_MAJOR)
        .minor(KERNEL_LOG_MINOR)
        .file_mode(0o600u32)
        .build()
        .context("Failed to build the kernel log device")
}

pub(crate) fn grant_node_privileges(spec: &mut Spec) -> Result<()> {
    let capabilities = all_capabilities()?;
    let process = spec
        .process_mut()
        .as_mut()
        .context("Runtime config has no process section")?;
    process.set_capabilities(Some(capabilities));
    process.set_no_new_privileges(Some(false));

    let mounts = node_mounts(spec.mounts().clone().unwrap_or_default())?;
    spec.set_mounts(Some(mounts));
    spec.set_hostname(None);

    let linux = spec
        .linux_mut()
        .as_mut()
        .context("Runtime config has no linux section")?;
    let mut namespaces = linux.namespaces().clone().unwrap_or_default();
    namespaces.retain(|namespace| namespace.typ() == LinuxNamespaceType::Mount);
    linux.set_namespaces(Some(namespaces));
    linux.set_masked_paths(None);
    linux.set_readonly_paths(None);
    linux.set_resources(None);
    linux.set_devices(Some(vec![kernel_log()?]));
    linux.set_rootfs_propagation(Some(SHARED_PROPAGATION.to_string()));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_node_profile_is_privileged() {
        let env = |value: &str| HashMap::from([(PROFILE_VARIABLE.to_string(), value.to_string())]);
        assert!(is_node(&env(NODE_PROFILE)));
        assert!(!is_node(&env("other")));
        assert!(!is_node(&HashMap::new()));
    }

    #[test]
    fn node_privileges_share_the_guest_devices_and_cgroups() {
        let mut spec = Spec::default();

        grant_node_privileges(&mut spec).unwrap();

        let linux = spec.linux().as_ref().unwrap();
        assert_eq!(linux.namespaces().as_ref().unwrap().len(), 1);
        assert!(linux.masked_paths().is_none());
        let binds: Vec<_> = spec
            .mounts()
            .as_ref()
            .unwrap()
            .iter()
            .filter(|mount| mount.typ().as_deref() == Some("bind"))
            .map(|mount| mount.destination().display().to_string())
            .collect();
        assert_eq!(binds, [HOST_TREE]);
    }
}
