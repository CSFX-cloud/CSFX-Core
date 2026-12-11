use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use crate::cmd;
use crate::vm_host;

pub const VM_UID_BASE: u32 = 400_000;
pub const VM_UID_COUNT: u32 = 65_536;
pub const LAUNCH_FILE: &str = "csfx-launch.json";
const AGENT_USER: &str = "csfx-agent";
const VM_DIR_MODE: u32 = 0o1770;
const VM_FILE_MODE: u32 = 0o660;
const UNIT_NOT_LOADED: &str = "not loaded";

static VM_UID_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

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

    pub fn unit_name(self, instance: &str) -> String {
        format!("csfx-vmm-{}@{instance}", self.name())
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

pub async fn claim_vm_uid(dir: &Path) -> Result<u32> {
    let state_dirs = VmmKind::ALL.map(VmmKind::state_dir);
    claim_vm_uid_among(dir, &state_dirs).await
}

async fn claim_vm_uid_among(dir: &Path, state_dirs: &[&Path]) -> Result<u32> {
    let _guard = VM_UID_LOCK.lock().await;
    refuse_symlinks(dir).await?;
    let current = tokio::fs::symlink_metadata(dir)
        .await
        .with_context(|| format!("Failed to stat vm directory {dir:?}"))?
        .gid();
    if is_vm_uid(current) {
        return Ok(current);
    }

    let taken = vm_uids_in_use(state_dirs).await?;
    let uid = (VM_UID_BASE..VM_UID_BASE + VM_UID_COUNT)
        .find(|uid| !taken.contains(uid))
        .context("no free vm uid left on this node")?;
    std::os::unix::fs::lchown(dir, None, Some(uid))
        .with_context(|| format!("Failed to hand {dir:?} over to vm uid {uid}"))?;
    tokio::fs::set_permissions(dir, std::fs::Permissions::from_mode(VM_DIR_MODE))
        .await
        .with_context(|| format!("Failed to restrict vm directory {dir:?}"))?;
    Ok(uid)
}

async fn refuse_symlinks(dir: &Path) -> Result<()> {
    let mut entries = tokio::fs::read_dir(dir)
        .await
        .with_context(|| format!("Failed to read vm directory {dir:?}"))?;
    while let Some(entry) = entries.next_entry().await? {
        anyhow::ensure!(
            !entry.file_type().await?.is_symlink(),
            "vm directory {dir:?} contains the symlink {:?}",
            entry.file_name()
        );
    }
    Ok(())
}

async fn vm_uids_in_use(state_dirs: &[&Path]) -> Result<HashSet<u32>> {
    let mut taken = HashSet::new();
    for state_dir in state_dirs {
        let mut entries = match tokio::fs::read_dir(state_dir).await {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e).with_context(|| format!("Failed to read {state_dir:?}")),
        };
        while let Some(entry) = entries.next_entry().await? {
            taken.insert(entry.metadata().await?.gid());
        }
    }
    Ok(taken)
}

pub fn hand_over(path: &Path, uid: u32) -> Result<()> {
    std::os::unix::fs::lchown(path, None, Some(uid))
        .and_then(|()| {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(VM_FILE_MODE))
        })
        .with_context(|| format!("Failed to hand {path:?} over to vm uid {uid}"))
}

pub fn grant_agent_access(dir: &Path) -> Result<()> {
    setfacl(&["-d", "-m", &format!("u:{AGENT_USER}:rwx,m::rwx")], dir)
}

pub fn grant_agent_search(dir: &Path) -> Result<()> {
    setfacl(&["-m", &format!("u:{AGENT_USER}:x")], dir)
}

fn setfacl(args: &[&str], path: &Path) -> Result<()> {
    let status = std::process::Command::new("setfacl")
        .args(args)
        .arg(path)
        .status()
        .context("Failed to execute setfacl")?;
    anyhow::ensure!(status.success(), "setfacl failed for {path:?}");
    Ok(())
}

pub async fn write_launch_manifest(dir: &Path, manifest: &LaunchManifest) -> Result<()> {
    vm_host::write_json(&dir.join(LAUNCH_FILE), manifest).await
}

pub fn staged_volume_path(dir: &Path, volume: &StagedVolume) -> PathBuf {
    dir.join(&volume.name)
}

pub async fn start(kind: VmmKind, instance: &str, properties: &[String]) -> Result<()> {
    let unit = kind.unit_name(instance);
    if !properties.is_empty() {
        let mut args = vec!["set-property", "--runtime", unit.as_str()];
        args.extend(properties.iter().map(String::as_str));
        cmd::run_ok("systemctl", &args, &[])
            .await
            .with_context(|| format!("Failed to set resource limits on {unit}"))?;
    }
    cmd::run_ok("systemctl", &["start", &unit], &[])
        .await
        .with_context(|| format!("Failed to start {unit}"))
}

pub async fn stop(kind: VmmKind, instance: &str, legacy_unit: &str) -> Result<()> {
    let unit = kind.unit_name(instance);
    cmd::run_ok("systemctl", &["stop", &unit], &[])
        .await
        .with_context(|| format!("Failed to stop {unit}"))?;
    cmd::run_ok("systemctl", &["stop", legacy_unit], &[UNIT_NOT_LOADED])
        .await
        .with_context(|| format!("Failed to stop {legacy_unit}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::FakeTools;

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("csfx-{label}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn kinds_round_trip_through_their_unit_names() {
        assert_eq!(VmmKind::parse("qemu"), Some(VmmKind::Qemu));
        assert_eq!(VmmKind::parse("firecracker"), Some(VmmKind::Firecracker));
        assert_eq!(VmmKind::parse("jailer"), None);
        assert_eq!(VmmKind::Qemu.unit_name("w-1"), "csfx-vmm-qemu@w-1");
        assert_eq!(
            VmmKind::Firecracker.unit_name("abc"),
            "csfx-vmm-firecracker@abc"
        );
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

    #[tokio::test]
    async fn claiming_without_chown_rights_fails_for_unowned_directories() {
        let root = temp_dir("vm-uids");
        let dir = root.join("vm");
        std::fs::create_dir_all(&dir).unwrap();

        let result = claim_vm_uid_among(&dir, &[root.as_path()]).await;

        if unsafe { libc::geteuid() } == 0 {
            let uid = result.unwrap();
            assert_eq!(uid, VM_UID_BASE);
            assert_eq!(
                claim_vm_uid_among(&dir, &[root.as_path()]).await.unwrap(),
                uid
            );
        } else {
            assert!(format!("{:#}", result.unwrap_err()).contains("vm uid"));
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[tokio::test]
    async fn uids_owned_by_existing_vm_directories_are_taken() {
        let root = temp_dir("vm-taken");
        std::fs::create_dir_all(root.join("a")).unwrap();
        let group = std::fs::metadata(root.join("a")).unwrap().gid();

        assert_eq!(
            vm_uids_in_use(&[root.as_path()]).await.unwrap(),
            HashSet::from([group])
        );
        assert!(vm_uids_in_use(&[Path::new("/nonexistent-csfx")])
            .await
            .unwrap()
            .is_empty());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[tokio::test]
    async fn vm_directories_with_symlinks_are_refused() {
        let root = temp_dir("vm-symlink");
        let dir = root.join("vm");
        std::fs::create_dir_all(&dir).unwrap();
        std::os::unix::fs::symlink("/etc/passwd", dir.join("boot.img")).unwrap();

        let error = claim_vm_uid_among(&dir, &[root.as_path()])
            .await
            .unwrap_err()
            .to_string();

        assert!(error.contains("contains the symlink"));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[tokio::test]
    async fn units_get_their_limits_before_they_start() {
        let tools = FakeTools::install(&[("systemctl", "exit 0")]);

        start(VmmKind::Qemu, "w1", &["CPUWeight=5".to_string()])
            .await
            .unwrap();
        start(VmmKind::Firecracker, "j1", &[]).await.unwrap();

        assert_eq!(
            tools.calls("systemctl"),
            vec![
                "set-property --runtime csfx-vmm-qemu@w1 CPUWeight=5".to_string(),
                "start csfx-vmm-qemu@w1".to_string(),
                "start csfx-vmm-firecracker@j1".to_string(),
            ]
        );
    }

    #[tokio::test]
    async fn stopping_tolerates_only_a_missing_legacy_unit() {
        {
            let tools = FakeTools::install(&[(
                "systemctl",
                r#"case "$*" in *csfx-qemu-x) echo 'Unit csfx-qemu-x.service not loaded.' >&2; exit 5;; esac"#,
            )]);
            stop(VmmKind::Qemu, "w1", "csfx-qemu-x").await.unwrap();
            assert_eq!(
                tools.calls("systemctl"),
                vec![
                    "stop csfx-vmm-qemu@w1".to_string(),
                    "stop csfx-qemu-x".to_string()
                ]
            );
        }
        {
            let _tools = FakeTools::install(&[(
                "systemctl",
                r#"case "$*" in *@w1) echo 'Unit csfx-vmm-qemu@w1.service not loaded.' >&2; exit 5;; esac"#,
            )]);
            assert!(stop(VmmKind::Qemu, "w1", "csfx-qemu-x").await.is_err());
        }
        let _tools = FakeTools::install(&[("systemctl", "echo 'Access denied' >&2\nexit 1")]);
        assert!(stop(VmmKind::Qemu, "w1", "csfx-qemu-x").await.is_err());
        assert!(start(VmmKind::Qemu, "w1", &[]).await.is_err());
    }

    #[test]
    fn agent_access_is_granted_through_a_default_acl() {
        {
            let tools = FakeTools::install(&[("setfacl", "exit 0")]);
            grant_agent_access(Path::new("/vm/w1")).unwrap();
            assert_eq!(
                tools.calls("setfacl"),
                vec!["-d -m u:csfx-agent:rwx,m::rwx /vm/w1".to_string()]
            );
        }
        {
            let tools = FakeTools::install(&[("setfacl", "exit 0")]);
            grant_agent_search(Path::new("/jail/root")).unwrap();
            assert_eq!(
                tools.calls("setfacl"),
                vec!["-m u:csfx-agent:x /jail/root".to_string()]
            );
        }
        let _tools = FakeTools::install(&[("setfacl", "exit 1")]);
        assert!(grant_agent_access(Path::new("/vm/w1")).is_err());
    }

    #[tokio::test]
    async fn launch_manifests_round_trip() {
        let dir = temp_dir("launch");
        let manifest = LaunchManifest {
            volumes: vec![StagedVolume {
                device_path: "/dev/rbd0".to_string(),
                name: "data-v1".to_string(),
            }],
            qemu_args: vec!["-m".to_string()],
            cpu_weight: 10,
            cpu_quota_micros: 50_000,
        };

        write_launch_manifest(&dir, &manifest).await.unwrap();

        let read: LaunchManifest =
            serde_json::from_slice(&std::fs::read(dir.join(LAUNCH_FILE)).unwrap()).unwrap();
        assert_eq!(read, manifest);
        assert_eq!(
            staged_volume_path(&dir, &manifest.volumes[0]),
            dir.join("data-v1")
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
