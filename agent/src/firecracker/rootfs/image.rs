use anyhow::{Context, Result};
use std::path::Path;
use tokio::process::Command;

use super::{GUEST_INIT_BINARY_PATH, ROOTFS_SIZE_MB};

pub(super) async fn set_executable(path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;

    let mut permissions = tokio::fs::metadata(path).await?.permissions();
    permissions.set_mode(0o755);
    tokio::fs::set_permissions(path, permissions).await?;

    Ok(())
}

pub(super) async fn guest_init_binary_version() -> Result<String> {
    match tokio::fs::read_link(GUEST_INIT_BINARY_PATH).await {
        Ok(target) => Ok(sanitize_cache_key_component(&target.to_string_lossy())),
        Err(_) => {
            let metadata = tokio::fs::metadata(GUEST_INIT_BINARY_PATH)
                .await
                .context("Failed to stat guest-init binary")?;
            let modified = metadata
                .modified()
                .context("Failed to read guest-init binary mtime")?;
            let since_epoch = modified
                .duration_since(std::time::UNIX_EPOCH)
                .context("Guest-init binary mtime before unix epoch")?;
            Ok(since_epoch.as_secs().to_string())
        }
    }
}

pub(super) fn sanitize_cache_key_component(value: &str) -> String {
    value
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

pub(super) async fn install_guest_init(extract_dir: &Path) -> Result<()> {
    let dest = extract_dir.join("sbin").join("csfx-guest-init");
    tokio::fs::create_dir_all(extract_dir.join("sbin"))
        .await
        .context("Failed to create sbin directory")?;

    tokio::fs::copy(GUEST_INIT_BINARY_PATH, &dest)
        .await
        .context("Failed to copy guest-init binary into rootfs")?;

    set_executable(&dest)
        .await
        .context("Failed to make guest-init binary executable")?;

    Ok(())
}

pub(super) async fn create_guest_root_dirs(extract_dir: &Path) -> Result<()> {
    for dir in ["dev", "proc", "sys", "etc"] {
        tokio::fs::create_dir_all(extract_dir.join(dir))
            .await
            .with_context(|| format!("Failed to create guest root directory {}", dir))?;
    }
    Ok(())
}

pub(super) async fn build_ext4_image(source_dir: &Path, image_path: &Path) -> Result<()> {
    let size_arg = format!("{}M", ROOTFS_SIZE_MB);

    let status = Command::new("truncate")
        .args(["-s", &size_arg])
        .arg(image_path)
        .status()
        .await
        .context("Failed to execute truncate")?;

    if !status.success() {
        anyhow::bail!("truncate failed for rootfs image {:?}", image_path);
    }

    let status = Command::new("mkfs.ext4")
        .args([
            "-F",
            "-E",
            "lazy_itable_init=1,lazy_journal_init=1,nodiscard",
            "-d",
        ])
        .arg(source_dir)
        .arg(image_path)
        .status()
        .await
        .context("Failed to execute mkfs.ext4")?;

    if !status.success() {
        anyhow::bail!("mkfs.ext4 failed for rootfs image {:?}", image_path);
    }

    Ok(())
}
