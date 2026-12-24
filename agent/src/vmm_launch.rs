use anyhow::{ensure, Context, Result};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::firecracker::runtime::{
    jailer_args, jailer_chroot_base_dir, jailer_vm_root_dir, API_SOCKET_NAME, STAGED_BOOT_FILES,
    STAGED_RESTORE_FILES, STATE_FILE_NAME,
};
use crate::vmm_unit::{
    grant_agent_access, grant_agent_search, is_valid_instance, is_vm_uid, staged_volume_path,
    LaunchManifest, StagedVolume, VmmKind, LAUNCH_FILE,
};

const STAGED_DEVICE_MODE: libc::mode_t = 0o600;
const VM_GROUPS: &str = "kvm";
const JAIL_DIR_MODE: u32 = 0o755;
const API_SOCKET_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);
const API_SOCKET_POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(50);

struct Launch {
    kind: VmmKind,
    instance: String,
    dir: PathBuf,
    uid: u32,
    manifest: LaunchManifest,
}

pub fn prepare(kind: Option<String>, instance: Option<String>) -> Result<()> {
    let launch = load(kind, instance)?;
    let target = match launch.kind {
        VmmKind::Firecracker => prepare_jail(&launch)?,
        VmmKind::Qemu => launch.dir.clone(),
    };
    for volume in &launch.manifest.volumes {
        stage_volume(volume, &target, launch.uid)?;
    }
    Ok(())
}

pub fn cleanup(kind: Option<String>, instance: Option<String>) -> Result<()> {
    let launch = load(kind, instance)?;
    match launch.kind {
        VmmKind::Firecracker => remove_jail(&launch.dir),
        VmmKind::Qemu => Ok(()),
    }
}

pub fn started(kind: Option<String>, instance: Option<String>) -> Result<()> {
    let launch = load(kind, instance)?;
    if launch.kind != VmmKind::Firecracker {
        return Ok(());
    }
    let root = jailer_vm_root_dir(&launch.dir, &launch.instance);
    wait_for_api_socket(&root.join(API_SOCKET_NAME))?;
    grant_agent_search(&root)
}

fn wait_for_api_socket(socket: &Path) -> Result<()> {
    let deadline = std::time::Instant::now() + API_SOCKET_TIMEOUT;
    while !socket.exists() {
        ensure!(
            std::time::Instant::now() < deadline,
            "firecracker did not create {socket:?} in time"
        );
        std::thread::sleep(API_SOCKET_POLL_INTERVAL);
    }
    Ok(())
}

pub fn exec(kind: Option<String>, instance: Option<String>) -> Result<()> {
    let launch = load(kind, instance)?;
    let mut command = match launch.kind {
        VmmKind::Firecracker => {
            let mut command = Command::new("jailer");
            command.args(jailer_args(
                &launch.instance,
                &launch.dir,
                launch.uid,
                &launch.manifest,
            ));
            command
        }
        VmmKind::Qemu => {
            let mut command = Command::new("setpriv");
            command.args(qemu_args(&launch));
            command
        }
    };
    Err(command.exec()).context("Failed to exec the vm monitor")
}

fn load(kind: Option<String>, instance: Option<String>) -> Result<Launch> {
    let kind = kind
        .as_deref()
        .and_then(VmmKind::parse)
        .context("unknown vmm kind")?;
    let instance = instance.context("missing vmm instance")?;
    ensure!(
        is_valid_instance(&instance),
        "invalid vmm instance {instance}"
    );

    let dir = kind.state_dir().join(&instance);
    ensure_no_symlinks(kind.state_dir(), &dir)?;
    let uid = std::fs::metadata(&dir)
        .with_context(|| format!("Failed to stat vm directory {dir:?}"))?
        .gid();
    ensure!(
        is_vm_uid(uid),
        "vm directory {dir:?} is not assigned to a vm uid"
    );

    let manifest = serde_json::from_slice(
        &std::fs::read(dir.join(LAUNCH_FILE)).context("Failed to read the launch manifest")?,
    )
    .context("Failed to parse the launch manifest")?;
    Ok(Launch {
        kind,
        instance,
        dir,
        uid,
        manifest,
    })
}

fn ensure_no_symlinks(state_dir: &Path, path: &Path) -> Result<()> {
    let resolved = std::fs::canonicalize(path)
        .with_context(|| format!("Failed to resolve vm directory {path:?}"))?;
    let expected = std::fs::canonicalize(state_dir)
        .with_context(|| format!("Failed to resolve {state_dir:?}"))?
        .join(path.strip_prefix(state_dir)?);
    ensure!(
        resolved == expected,
        "vm directory {path:?} must not contain symlinks"
    );
    Ok(())
}

fn remove_jail(dir: &Path) -> Result<()> {
    let jail = jailer_chroot_base_dir(dir);
    if std::fs::symlink_metadata(&jail).is_ok() {
        std::fs::remove_dir_all(&jail)
            .with_context(|| format!("Failed to remove stale jail {jail:?}"))?;
    }
    Ok(())
}

fn staged_files(dir: &Path) -> &'static [&'static str] {
    if dir.join(STATE_FILE_NAME).exists() {
        &STAGED_RESTORE_FILES
    } else {
        &STAGED_BOOT_FILES
    }
}

fn prepare_jail(launch: &Launch) -> Result<PathBuf> {
    remove_jail(&launch.dir)?;
    let root = jailer_vm_root_dir(&launch.dir, &launch.instance);
    std::fs::create_dir_all(&root).with_context(|| format!("Failed to create jail {root:?}"))?;
    let jail = jailer_chroot_base_dir(&launch.dir);
    for dir in root.ancestors().take_while(|dir| dir.starts_with(&jail)) {
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(JAIL_DIR_MODE))
            .with_context(|| format!("Failed to open {dir:?} to the agent"))?;
    }
    for name in staged_files(&launch.dir) {
        std::fs::rename(launch.dir.join(name), root.join(name))
            .with_context(|| format!("Failed to move {name} into the jail"))?;
    }
    grant_agent_access(&root)?;
    Ok(root)
}

fn stage_volume(volume: &StagedVolume, target_dir: &Path, uid: u32) -> Result<()> {
    ensure!(
        is_valid_instance(&volume.name),
        "invalid staged volume name {}",
        volume.name
    );
    let device = stageable_device(&volume.device_path)?;
    let target = staged_volume_path(target_dir, volume);
    match std::fs::remove_file(&target) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            return Err(e).with_context(|| format!("Failed to replace {target:?}"))
        }
        _ => {}
    }

    let target_cstr = std::ffi::CString::new(target.as_os_str().as_bytes())
        .context("Invalid staged volume path")?;
    let result = unsafe {
        libc::mknod(
            target_cstr.as_ptr(),
            libc::S_IFBLK | STAGED_DEVICE_MODE,
            device,
        )
    };
    ensure!(
        result == 0,
        "mknod failed for {target:?}: {}",
        std::io::Error::last_os_error()
    );
    std::os::unix::fs::lchown(&target, Some(uid), Some(uid))
        .with_context(|| format!("Failed to hand {target:?} over to vm uid {uid}"))
}

fn stageable_device(device_path: &str) -> Result<libc::dev_t> {
    let resolved = std::fs::canonicalize(device_path)
        .with_context(|| format!("Failed to resolve volume device {device_path}"))?;
    ensure!(
        crate::rbd::is_volume_device(&resolved),
        "{resolved:?} is not a volume block device"
    );
    let metadata = std::fs::metadata(&resolved)
        .with_context(|| format!("Failed to stat volume device {resolved:?}"))?;
    ensure!(
        metadata.file_type().is_block_device(),
        "{resolved:?} is not a block device"
    );
    Ok(metadata.rdev() as libc::dev_t)
}

fn qemu_args(launch: &Launch) -> Vec<String> {
    let uid = launch.uid.to_string();
    let mut args = vec![
        format!("--reuid={uid}"),
        format!("--regid={uid}"),
        format!("--groups={VM_GROUPS}"),
        "--inh-caps=-all".to_string(),
        "--bounding-set=-all".to_string(),
        "--no-new-privs".to_string(),
        "--".to_string(),
        crate::qemu::runtime::qemu_bin_path(),
    ];
    args.extend(launch.manifest.qemu_args.iter().cloned());
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    fn qemu_launch(qemu_args: Vec<String>) -> Launch {
        Launch {
            kind: VmmKind::Qemu,
            instance: "w1".to_string(),
            dir: PathBuf::from("/srv/vm/w1"),
            uid: 400_007,
            manifest: LaunchManifest {
                qemu_args,
                ..LaunchManifest::default()
            },
        }
    }

    #[test]
    fn host_paths_outside_dev_are_rejected_before_staging() {
        assert!(stageable_device("/etc/passwd").is_err());
        assert!(stageable_device("/nonexistent/rbd0").is_err());
    }

    #[test]
    fn staged_volume_names_must_be_plain_file_names() {
        let volume = StagedVolume {
            device_path: "/dev/rbd0".to_string(),
            name: "../escape".to_string(),
        };
        let error = stage_volume(&volume, Path::new("/tmp"), 400_000).unwrap_err();
        assert!(error.to_string().contains("invalid staged volume name"));
    }

    #[test]
    fn qemu_drops_to_the_vm_uid_without_capabilities() {
        let args = qemu_args(&qemu_launch(vec!["-m".to_string(), "512".to_string()]));

        assert_eq!(
            &args[..7],
            [
                "--reuid=400007",
                "--regid=400007",
                "--groups=kvm",
                "--inh-caps=-all",
                "--bounding-set=-all",
                "--no-new-privs",
                "--"
            ]
        );
        assert_eq!(&args[8..], ["-m", "512"]);
    }

    #[test]
    fn unknown_kinds_and_unsafe_instances_are_refused() {
        assert!(load(Some("docker".to_string()), Some("w1".to_string())).is_err());
        assert!(load(Some("qemu".to_string()), None).is_err());
        let error = load(Some("qemu".to_string()), Some("../x".to_string()))
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains("invalid vmm instance"));
    }

    #[test]
    fn symlinked_vm_directories_are_refused() {
        let root = std::env::temp_dir().join(format!("csfx-link-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("real")).unwrap();
        std::os::unix::fs::symlink(root.join("real"), root.join("link")).unwrap();

        assert!(ensure_no_symlinks(&root, &root.join("real")).is_ok());
        assert!(ensure_no_symlinks(&root, &root.join("link")).is_err());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
