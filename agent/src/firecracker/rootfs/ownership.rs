use anyhow::{ensure, Context, Result};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use tokio::process::Command;

const FILE_TYPE_MASK: u32 = 0o170000;
const PERMISSION_MASK: u32 = 0o7777;
const OWNER_DIRECTORY_ACCESS: u32 = 0o700;
const OWNER_FILE_ACCESS: u32 = 0o600;
const DEBUGFS_BANNER: &str = "debugfs ";

#[derive(Debug, Clone, Copy, PartialEq)]
struct Owner {
    uid: u64,
    gid: u64,
    mode: u32,
}

#[derive(Debug, Default)]
pub struct Ownership {
    entries: BTreeMap<PathBuf, Owner>,
}

impl Ownership {
    pub(super) fn record(&mut self, path: &Path, header: &tar::Header) -> Result<()> {
        let owner = Owner {
            uid: header.uid().context("Invalid entry uid")?,
            gid: header.gid().context("Invalid entry gid")?,
            mode: header.mode().context("Invalid entry mode")? & PERMISSION_MASK,
        };
        self.entries.insert(normalized(path), owner);
        Ok(())
    }

    pub(super) fn forget(&mut self, path: &Path) {
        let path = normalized(path);
        self.entries.retain(|entry, _| !entry.starts_with(&path));
    }

    pub(super) fn forget_children(&mut self, path: &Path) {
        let path = normalized(path);
        self.entries
            .retain(|entry, _| !entry.starts_with(&path) || *entry == path);
    }

    fn debugfs_script(&self, source_root: &Path, image_root: &Path) -> Result<String> {
        let mut script = String::new();
        for (relative, owner) in &self.entries {
            let Ok(metadata) = std::fs::symlink_metadata(source_root.join(relative)) else {
                continue;
            };
            let target = image_root.join(relative);
            let target = target
                .to_str()
                .filter(|target| !target.contains(['"', '\n', '\\']))
                .with_context(|| format!("Unsupported image path {target:?}"))?;
            let mode = (metadata.mode() & FILE_TYPE_MASK) | owner.mode;
            writeln!(script, "sif \"{target}\" uid {}", owner.uid)?;
            writeln!(script, "sif \"{target}\" gid {}", owner.gid)?;
            writeln!(script, "sif \"{target}\" mode 0{mode:o}")?;
        }
        Ok(script)
    }

    pub(super) async fn apply_to_image(
        &self,
        source_root: &Path,
        image_root: &Path,
        image_path: &Path,
    ) -> Result<()> {
        let script_path = image_path.with_extension("debugfs");
        tokio::fs::write(&script_path, self.debugfs_script(source_root, image_root)?)
            .await
            .context("Failed to write the ownership script")?;
        let output = Command::new("debugfs")
            .arg("-w")
            .arg("-f")
            .arg(&script_path)
            .arg(image_path)
            .output()
            .await
            .context("Failed to execute debugfs");
        tokio::fs::remove_file(&script_path).await.ok();
        let output = output?;
        let stderr = String::from_utf8_lossy(&output.stderr);
        let failures: Vec<&str> = stderr
            .lines()
            .filter(|line| !line.starts_with(DEBUGFS_BANNER))
            .collect();
        ensure!(
            output.status.success() && failures.is_empty(),
            "debugfs failed to apply image ownership: {}",
            failures.join("; ")
        );
        Ok(())
    }
}

pub(super) fn keep_owner_access(path: &Path) -> Result<()> {
    let metadata = std::fs::symlink_metadata(path)
        .with_context(|| format!("Failed to inspect unpacked entry {path:?}"))?;
    if metadata.file_type().is_symlink() {
        return Ok(());
    }
    let access = if metadata.is_dir() {
        OWNER_DIRECTORY_ACCESS
    } else {
        OWNER_FILE_ACCESS
    };
    std::fs::set_permissions(
        path,
        std::fs::Permissions::from_mode(metadata.mode() & PERMISSION_MASK | access),
    )
    .with_context(|| format!("Failed to keep owner access on {path:?}"))
}

pub(super) fn normalized(path: &Path) -> PathBuf {
    path.components()
        .filter_map(|component| match component {
            Component::Normal(name) => Some(name),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(uid: u64, gid: u64, mode: u32) -> tar::Header {
        let mut header = tar::Header::new_gnu();
        header.set_uid(uid);
        header.set_gid(gid);
        header.set_mode(mode);
        header
    }

    fn temp_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("csfx-owner-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("etc")).unwrap();
        std::fs::write(dir.join("etc/shadow"), "x").unwrap();
        dir
    }

    #[test]
    fn recorded_owners_become_debugfs_commands_with_the_file_type() {
        let dir = temp_dir();
        let mut ownership = Ownership::default();
        ownership
            .record(Path::new("./etc/"), &header(0, 0, 0o755))
            .unwrap();
        ownership
            .record(Path::new("etc/shadow"), &header(0, 42, 0o4640))
            .unwrap();
        ownership
            .record(Path::new("etc/missing"), &header(1, 1, 0o644))
            .unwrap();

        let script = ownership
            .debugfs_script(&dir, Path::new("/csfx-bundle/rootfs"))
            .unwrap();

        assert_eq!(
            script,
            "sif \"/csfx-bundle/rootfs/etc\" uid 0\n\
             sif \"/csfx-bundle/rootfs/etc\" gid 0\n\
             sif \"/csfx-bundle/rootfs/etc\" mode 040755\n\
             sif \"/csfx-bundle/rootfs/etc/shadow\" uid 0\n\
             sif \"/csfx-bundle/rootfs/etc/shadow\" gid 42\n\
             sif \"/csfx-bundle/rootfs/etc/shadow\" mode 0104640\n"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn whiteouts_drop_recorded_entries() {
        let mut ownership = Ownership::default();
        for path in ["etc", "etc/a", "etc/b/c", "usr"] {
            ownership
                .record(Path::new(path), &header(0, 0, 0o755))
                .unwrap();
        }

        ownership.forget_children(Path::new("etc/"));
        assert_eq!(ownership.entries.len(), 2);
        ownership.forget(Path::new("usr"));
        assert_eq!(
            ownership.entries.keys().collect::<Vec<_>>(),
            vec![Path::new("etc")]
        );
    }

    #[test]
    fn unpacked_entries_stay_accessible_to_their_owner() {
        let dir = temp_dir();
        std::fs::set_permissions(
            dir.join("etc/shadow"),
            std::fs::Permissions::from_mode(0o040),
        )
        .unwrap();
        std::fs::set_permissions(dir.join("etc"), std::fs::Permissions::from_mode(0o555)).unwrap();

        keep_owner_access(&dir.join("etc")).unwrap();
        keep_owner_access(&dir.join("etc/shadow")).unwrap();

        let mode = |path: &str| std::fs::metadata(dir.join(path)).unwrap().mode() & 0o777;
        assert_eq!(mode("etc"), 0o755);
        assert_eq!(mode("etc/shadow"), 0o640);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn paths_that_debugfs_cannot_quote_are_refused() {
        let dir = temp_dir();
        std::fs::write(dir.join("etc/a\"b"), "x").unwrap();
        let mut ownership = Ownership::default();
        ownership
            .record(Path::new("etc/a\"b"), &header(0, 0, 0o644))
            .unwrap();

        assert!(ownership.debugfs_script(&dir, Path::new("/r")).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
