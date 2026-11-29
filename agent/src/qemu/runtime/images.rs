use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use tokio::process::Command;
use tracing::info;

use super::iso_cache_path;

fn iso_download_client() -> Result<reqwest::Client> {
    let ca_pem = crate::pki::AgentPki::load_ca_pem().context("Failed to load cluster CA")?;
    let ca = reqwest::Certificate::from_pem(ca_pem.as_bytes()).context("Invalid cluster CA")?;
    reqwest::Client::builder()
        .tls_certs_merge([ca])
        .build()
        .context("Failed to build iso download client")
}

pub(super) async fn ensure_iso_cached(workload_id: &str, iso_url: &str) -> Result<PathBuf> {
    let path = iso_cache_path(workload_id);
    if tokio::fs::metadata(&path).await.is_ok() {
        return Ok(path);
    }

    info!(workload_id = %workload_id, "Downloading vm iso image");

    let client = iso_download_client()?;

    let response = client
        .get(iso_url)
        .send()
        .await
        .context("Failed to request iso image")?
        .error_for_status()
        .context("Iso download request failed")?;

    let tmp_path = path.with_extension("iso.tmp");
    let mut file = tokio::fs::File::create(&tmp_path)
        .await
        .context("Failed to create iso temp file")?;

    let mut stream = response.bytes_stream();
    use futures_util::StreamExt;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.context("Failed to read iso download chunk")?;
        tokio::io::AsyncWriteExt::write_all(&mut file, &chunk)
            .await
            .context("Failed to write iso chunk to disk")?;
    }

    tokio::fs::rename(&tmp_path, &path)
        .await
        .context("Failed to finalize iso image")?;

    info!(workload_id = %workload_id, path = ?path, "Vm iso image cached");

    Ok(path)
}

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
