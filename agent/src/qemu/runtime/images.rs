use anyhow::{Context, Result};
use std::path::Path;
use tokio::process::Command;

pub(super) async fn ensure_raw_image(path: &Path) -> Result<()> {
    let output = Command::new("qemu-img")
        .args(["info", "--output=json"])
        .arg(path)
        .output()
        .await
        .context("Failed to execute qemu-img info")?;

    if !output.status.success() {
        anyhow::bail!("qemu-img info failed for iso {}", path.display());
    }

    let info: serde_json::Value =
        serde_json::from_slice(&output.stdout).context("Failed to parse qemu-img info output")?;
    match info["format"].as_str() {
        Some("raw") => Ok(()),
        format => anyhow::bail!(
            "iso {} has unsupported format {}",
            path.display(),
            format.unwrap_or("unknown")
        ),
    }
}

pub(super) async fn ensure_boot_disk(path: &str, size_bytes: i64) -> Result<()> {
    let size = size_bytes.to_string();
    match tokio::fs::metadata(path).await {
        Ok(metadata)
            if i64::try_from(metadata.len()).is_ok_and(|current| current >= size_bytes) =>
        {
            Ok(())
        }
        Ok(_) => run_qemu_img(&["resize", "-f", "raw", path, &size], "resize", path).await,
        Err(_) => run_qemu_img(&["create", "-f", "raw", path, &size], "create", path).await,
    }
}

async fn run_qemu_img(args: &[&str], action: &str, path: &str) -> Result<()> {
    let status = Command::new("qemu-img")
        .args(args)
        .status()
        .await
        .with_context(|| format!("Failed to execute qemu-img {action}"))?;

    if !status.success() {
        anyhow::bail!("qemu-img {} failed for boot disk {}", action, path);
    }

    Ok(())
}
