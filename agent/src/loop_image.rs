use anyhow::{anyhow, Context, Result};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use tokio::process::Command;

#[derive(Debug, PartialEq, Eq)]
pub struct LoopEntry {
    pub device: String,
    pub back_file: PathBuf,
    pub backing: Option<(u64, String)>,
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
    #[serde(rename = "back-ino", default)]
    back_ino: Option<u64>,
    #[serde(rename = "back-maj:min", default)]
    back_device: Option<String>,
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
    parse(
        &losetup(&[
            "--list",
            "--json",
            "--output",
            "NAME,BACK-FILE,BACK-INO,BACK-MAJ:MIN",
        ])
        .await?,
    )
}

pub async fn devices_of(path: &Path) -> Result<Vec<String>> {
    let identity = file_identity(path);
    Ok(list()
        .await?
        .into_iter()
        .filter(|entry| backs(entry, path, identity.as_ref()))
        .map(|entry| entry.device)
        .collect())
}

fn file_identity(path: &Path) -> Option<(u64, String)> {
    use std::os::unix::fs::MetadataExt;
    let metadata = std::fs::metadata(path).ok()?;
    let device = metadata.dev();
    Some((
        metadata.ino(),
        format!("{}:{}", libc::major(device), libc::minor(device)),
    ))
}

fn backs(entry: &LoopEntry, path: &Path, identity: Option<&(u64, String)>) -> bool {
    match (&entry.backing, identity) {
        (Some(backing), Some(identity)) => backing == identity,
        _ => entry.back_file == path,
    }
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
                backing: entry.back_ino.zip(entry.back_device),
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
            {"name":"/dev/loop1","back-file":"/ceph/osd-0.img","back-ino":12,"back-maj:min":"254:16"},
            {"name":"/dev/loop3","back-file":null}
        ]}"#;
        assert_eq!(
            parse(raw).unwrap(),
            vec![
                LoopEntry {
                    device: "/dev/loop0".to_string(),
                    back_file: PathBuf::from("/vol/a.img"),
                    backing: None,
                },
                LoopEntry {
                    device: "/dev/loop1".to_string(),
                    back_file: PathBuf::from("/ceph/osd-0.img"),
                    backing: Some((12, "254:16".to_string())),
                },
            ]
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

    #[test]
    fn devices_match_by_inode_when_the_path_is_namespaced() {
        let entry = |back_file: &str, backing: Option<(u64, &str)>| LoopEntry {
            device: "/dev/loop1".to_string(),
            back_file: PathBuf::from(back_file),
            backing: backing.map(|(ino, device)| (ino, device.to_string())),
        };
        let path = Path::new("/var/lib/csfx-data/ceph/osd-0.img");
        let identity = (12, "254:16".to_string());
        assert!(backs(
            &entry("/ceph/osd-0.img", Some((12, "254:16"))),
            path,
            Some(&identity)
        ));
        assert!(!backs(
            &entry("/ceph/osd-0.img", Some((13, "254:16"))),
            path,
            Some(&identity)
        ));
        assert!(backs(
            &entry("/var/lib/csfx-data/ceph/osd-0.img", None),
            path,
            Some(&identity)
        ));
        assert!(!backs(&entry("/ceph/osd-0.img", None), path, None));
    }
}
