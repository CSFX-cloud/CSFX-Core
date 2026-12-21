use anyhow::{anyhow, Context, Result};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use tokio::process::Command;

#[derive(Debug, PartialEq, Eq)]
pub struct LoopEntry {
    pub device: String,
    pub back_file: PathBuf,
}

#[derive(Deserialize)]
struct Listing {
    #[serde(default)]
    loopdevices: Vec<RawEntry>,
}

#[derive(Deserialize)]
struct RawEntry {
    name: String,
    #[serde(rename = "back-file")]
    back_file: Option<String>,
}

pub async fn ensure_len(path: &Path, bytes: u64) -> Result<bool> {
    let parent = path.parent().context("image path has no parent")?;
    tokio::fs::create_dir_all(parent)
        .await
        .with_context(|| format!("Failed to create {parent:?}"))?;
    let file = tokio::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .await
        .with_context(|| format!("Failed to open image {path:?}"))?;
    if file.metadata().await?.len() >= bytes {
        return Ok(false);
    }
    file.set_len(bytes)
        .await
        .with_context(|| format!("Failed to size image {path:?}"))?;
    Ok(true)
}

pub async fn list() -> Result<Vec<LoopEntry>> {
    parse(&losetup(&["--list", "--json", "--output", "NAME,BACK-FILE"]).await?)
}

pub async fn devices_of(path: &Path) -> Result<Vec<String>> {
    Ok(list()
        .await?
        .into_iter()
        .filter(|entry| entry.back_file == path)
        .map(|entry| entry.device)
        .collect())
}

pub async fn attach(path: &Path) -> Result<String> {
    if let Some(device) = devices_of(path).await?.into_iter().next() {
        losetup(&["--set-capacity", &device]).await?;
        return Ok(device);
    }
    let device = losetup(&["--find", "--show", &path.to_string_lossy()]).await?;
    Ok(device.trim().to_string())
}

pub async fn detach(device: &str) -> Result<()> {
    losetup(&["--detach", device]).await.map(drop)
}

async fn losetup(args: &[&str]) -> Result<String> {
    let output = Command::new("losetup")
        .args(args)
        .output()
        .await
        .context("Failed to execute losetup")?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(anyhow!("losetup failed args={args:?} {}", stderr.trim()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn parse(raw: &str) -> Result<Vec<LoopEntry>> {
    if raw.trim().is_empty() {
        return Ok(Vec::new());
    }
    let listing: Listing = serde_json::from_str(raw).context("Invalid losetup output")?;
    Ok(listing
        .loopdevices
        .into_iter()
        .filter_map(|entry| {
            Some(LoopEntry {
                device: entry.name,
                back_file: PathBuf::from(entry.back_file?),
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listings_keep_only_file_backed_devices() {
        let raw = r#"{"loopdevices":[
            {"name":"/dev/loop0","back-file":"/vol/a.img"},
            {"name":"/dev/loop3","back-file":null}
        ]}"#;
        assert_eq!(
            parse(raw).unwrap(),
            vec![LoopEntry {
                device: "/dev/loop0".to_string(),
                back_file: PathBuf::from("/vol/a.img")
            }]
        );
        assert!(parse("").unwrap().is_empty());
        assert!(parse("nope").is_err());
    }

    #[tokio::test]
    async fn images_are_created_sparse_and_only_ever_grow() {
        let dir = std::env::temp_dir().join(format!("csfx-loop-image-{}", uuid::Uuid::new_v4()));
        let path = dir.join("nested").join("a.img");
        assert!(ensure_len(&path, 2048).await.unwrap());
        assert!(!ensure_len(&path, 1024).await.unwrap());
        assert_eq!(std::fs::metadata(&path).unwrap().len(), 2048);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
