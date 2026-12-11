use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const VM_UID_BASE: u32 = 400_000;
pub const VM_UID_COUNT: u32 = 65_536;
pub const LAUNCH_FILE: &str = "csfx-launch.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VmmKind {
    Firecracker,
    Qemu,
}

impl VmmKind {
    const ALL: [VmmKind; 2] = [VmmKind::Firecracker, VmmKind::Qemu];

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }

    fn name(self) -> &'static str {
        match self {
            VmmKind::Firecracker => "firecracker",
            VmmKind::Qemu => "qemu",
        }
    }

    pub fn state_dir(self) -> &'static Path {
        Path::new(match self {
            VmmKind::Firecracker => crate::firecracker::runtime::JAILER_BASE_DIR,
            VmmKind::Qemu => crate::qemu::runtime::VM_STATE_DIR,
        })
    }
}

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LaunchManifest {
    pub volumes: Vec<StagedVolume>,
    #[serde(default)]
    pub qemu_args: Vec<String>,
    #[serde(default)]
    pub cpu_weight: u32,
    #[serde(default)]
    pub cpu_quota_micros: u64,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct StagedVolume {
    pub device_path: String,
    pub name: String,
}

pub fn is_vm_uid(uid: u32) -> bool {
    (VM_UID_BASE..VM_UID_BASE + VM_UID_COUNT).contains(&uid)
}

pub fn is_valid_instance(instance: &str) -> bool {
    !instance.is_empty()
        && instance.len() <= 64
        && instance
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
}

pub fn staged_volume_path(dir: &Path, volume: &StagedVolume) -> PathBuf {
    dir.join(&volume.name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_are_parsed_by_name() {
        assert_eq!(VmmKind::parse("qemu"), Some(VmmKind::Qemu));
        assert_eq!(VmmKind::parse("firecracker"), Some(VmmKind::Firecracker));
        assert_eq!(VmmKind::parse("jailer"), None);
    }

    #[test]
    fn instances_are_limited_to_unit_safe_identifiers() {
        assert!(is_valid_instance("0f3a-11ee"));
        assert!(!is_valid_instance(""));
        assert!(!is_valid_instance("../etc"));
        assert!(!is_valid_instance("a b"));
        assert!(!is_valid_instance(&"a".repeat(65)));
    }

    #[test]
    fn vm_uids_stay_inside_the_reserved_range() {
        assert!(is_vm_uid(VM_UID_BASE));
        assert!(is_vm_uid(VM_UID_BASE + VM_UID_COUNT - 1));
        assert!(!is_vm_uid(VM_UID_BASE + VM_UID_COUNT));
        assert!(!is_vm_uid(0));
    }

    #[test]
    fn staged_volumes_live_in_the_target_directory() {
        let volume = StagedVolume {
            device_path: "/dev/rbd0".to_string(),
            name: "data-v1".to_string(),
        };
        assert_eq!(
            staged_volume_path(Path::new("/vm"), &volume),
            Path::new("/vm/data-v1")
        );
    }
}
