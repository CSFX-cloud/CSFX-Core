use anyhow::{Context, Result};
use oci_client::config::ConfigFile;
use oci_spec::runtime::{
    get_default_namespaces, Capabilities, Capability, LinuxBuilder, LinuxCapabilitiesBuilder,
    LinuxNamespaceType, PosixRlimitBuilder, PosixRlimitType, ProcessBuilder, RootBuilder, Spec,
    SpecBuilder, User, UserBuilder,
};
use std::path::Path;
use tracing::debug;

use super::CONTAINER_ROOTFS_DIR;

const OPEN_FILES_LIMIT: u64 = 65536;

pub(super) async fn write_runtime_config(config_data: &[u8], extract_dir: &Path) -> Result<()> {
    let config_file: ConfigFile =
        serde_json::from_slice(config_data).context("Failed to parse image config")?;
    let config = config_file.config.unwrap_or_default();

    let spec = build_runtime_spec(&config)?;
    let config_path = extract_dir.join("config.json");

    tokio::task::spawn_blocking(move || spec.save(&config_path))
        .await
        .context("Runtime spec save task panicked")?
        .context("Failed to write runtime config.json")
}

pub(super) fn build_runtime_spec(config: &oci_client::config::Config) -> Result<Spec> {
    let mut argv: Vec<String> = Vec::new();
    argv.extend(config.entrypoint.clone().unwrap_or_default());
    argv.extend(config.cmd.clone().unwrap_or_default());
    if argv.is_empty() {
        argv.push("sh".to_string());
    }

    let mut env = config.env.clone().unwrap_or_default();
    if !env.iter().any(|entry| entry.starts_with("PATH=")) {
        env.push("PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin".to_string());
    }

    let cwd = config
        .working_dir
        .clone()
        .filter(|dir| !dir.is_empty())
        .unwrap_or_else(|| "/".to_string());

    let user = parse_oci_user(config.user.as_deref());
    debug!(
        stage = "build_runtime_spec",
        image_user = ?config.user,
        resolved_uid = user.uid(),
        resolved_gid = user.gid(),
        argv = ?argv,
        cwd = %cwd,
        "Resolved container process identity"
    );

    let capabilities = LinuxCapabilitiesBuilder::default()
        .bounding(default_container_capabilities())
        .effective(default_container_capabilities())
        .permitted(default_container_capabilities())
        .build()
        .context("Failed to build runtime capabilities spec")?;

    let open_files = PosixRlimitBuilder::default()
        .typ(PosixRlimitType::RlimitNofile)
        .soft(OPEN_FILES_LIMIT)
        .hard(OPEN_FILES_LIMIT)
        .build()
        .context("Failed to build runtime limits spec")?;

    let mut process = ProcessBuilder::default()
        .terminal(false)
        .user(user)
        .args(argv)
        .env(env)
        .cwd(cwd)
        .capabilities(capabilities)
        .rlimits(vec![open_files])
        .build()
        .context("Failed to build runtime process spec")?;
    process.set_no_new_privileges(None);

    let root = RootBuilder::default()
        .path(CONTAINER_ROOTFS_DIR)
        .readonly(false)
        .build()
        .context("Failed to build runtime root spec")?;

    let namespaces: Vec<_> = get_default_namespaces()
        .into_iter()
        .filter(|ns| ns.typ() != LinuxNamespaceType::Network)
        .collect();

    let linux = LinuxBuilder::default()
        .namespaces(namespaces)
        .build()
        .context("Failed to build runtime linux spec")?;

    SpecBuilder::default()
        .process(process)
        .root(root)
        .linux(linux)
        .hostname("csfx".to_string())
        .build()
        .context("Failed to build runtime spec")
}

pub(super) fn default_container_capabilities() -> Capabilities {
    [
        Capability::AuditWrite,
        Capability::Chown,
        Capability::DacOverride,
        Capability::Fowner,
        Capability::Fsetid,
        Capability::Kill,
        Capability::Mknod,
        Capability::NetBindService,
        Capability::NetRaw,
        Capability::Setfcap,
        Capability::Setgid,
        Capability::Setpcap,
        Capability::Setuid,
        Capability::SysChroot,
    ]
    .into_iter()
    .collect()
}

pub(super) fn parse_oci_user(user: Option<&str>) -> User {
    let Some(user) = user else {
        return UserBuilder::default().uid(0u32).gid(0u32).build().unwrap();
    };

    let (uid_part, gid_part) = match user.split_once(':') {
        Some((uid, gid)) => (uid, Some(gid)),
        None => (user, None),
    };

    let uid: u32 = uid_part.parse().unwrap_or(0);
    let gid: u32 = gid_part.and_then(|g| g.parse().ok()).unwrap_or(0);

    UserBuilder::default().uid(uid).gid(gid).build().unwrap()
}
