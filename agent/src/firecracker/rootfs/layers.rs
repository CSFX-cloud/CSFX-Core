use anyhow::{Context, Result};
use flate2::read::GzDecoder;
use std::io::{BufReader, Read};
use std::path::{Component, Path, PathBuf};

use super::ownership::{keep_owner_access, normalized, Ownership};
use super::{WHITEOUT_OPAQUE_MARKER, WHITEOUT_PREFIX};

pub(super) struct LimitedReader<R> {
    inner: R,
    remaining: u64,
}

impl<R: Read> Read for LimitedReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let read = self.inner.read(buf)?;
        self.remaining = self
            .remaining
            .checked_sub(read as u64)
            .ok_or_else(|| std::io::Error::other("Unpacked image size limit exceeded"))?;
        Ok(read)
    }
}

pub(super) async fn extract_layer(
    archive_path: &Path,
    dest: &Path,
    budget: u64,
    mut ownership: Ownership,
) -> Result<(u64, Ownership)> {
    let archive_path = archive_path.to_path_buf();
    let dest = dest.to_path_buf();

    tokio::task::spawn_blocking(move || {
        let file = std::fs::File::open(&archive_path).context("Failed to open downloaded layer")?;
        let unpacked = extract_layer_blocking(BufReader::new(file), &dest, budget, &mut ownership)?;
        Ok((unpacked, ownership))
    })
    .await
    .context("Layer extraction task panicked")?
}

pub fn extract_layer_blocking(
    gzip: impl Read,
    dest: &Path,
    budget: u64,
    ownership: &mut Ownership,
) -> Result<u64> {
    let decoder = LimitedReader {
        inner: GzDecoder::new(gzip),
        remaining: budget,
    };
    let mut archive = tar::Archive::new(decoder);
    archive.set_preserve_ownerships(false);
    archive.set_preserve_permissions(true);
    let entries = archive.entries().context("Failed to read layer entries")?;
    for entry in entries {
        let mut entry = entry.context("Failed to read layer entry")?;
        let path = entry.path().context("Invalid entry path")?.into_owned();

        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            if name == WHITEOUT_OPAQUE_MARKER {
                clear_opaque_directory(dest, &path)?;
                ownership.forget_children(path.parent().unwrap_or_else(|| Path::new("")));
                continue;
            }
            if let Some(deleted) = name.strip_prefix(WHITEOUT_PREFIX) {
                apply_whiteout(dest, &path, deleted)?;
                ownership.forget(&path.with_file_name(deleted));
                continue;
            }
        }

        let unpacked = entry
            .unpack_in(dest)
            .with_context(|| format!("Failed to unpack {:?}", path))?;

        if !unpacked {
            anyhow::bail!("Refused to unpack unsafe layer entry path {:?}", path);
        }
        if !entry.header().entry_type().is_hard_link() {
            ownership.record(&path, entry.header())?;
            keep_owner_access(&dest.join(normalized(&path)))?;
        }
    }

    Ok(budget - archive.into_inner().remaining)
}

pub(super) fn resolve_directory_within(dest: &Path, relative: &Path) -> Result<PathBuf> {
    let mut resolved = dest.to_path_buf();
    for component in relative.components() {
        let Component::Normal(name) = component else {
            if component == Component::CurDir {
                continue;
            }
            anyhow::bail!("Refused layer whiteout path {:?}", relative);
        };
        resolved.push(name);
        match std::fs::symlink_metadata(&resolved) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                anyhow::bail!("Refused layer whiteout path through symlink {:?}", relative)
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(error)
                    .with_context(|| format!("Failed to inspect whiteout path {:?}", resolved))
            }
        }
    }
    Ok(resolved)
}

pub(super) fn clear_opaque_directory(dest: &Path, whiteout_path: &Path) -> Result<()> {
    let Some(parent) = whiteout_path.parent() else {
        return Ok(());
    };
    let target_dir = resolve_directory_within(dest, parent)?;
    if target_dir.is_dir() {
        std::fs::remove_dir_all(&target_dir)
            .with_context(|| format!("Failed to clear opaque directory {:?}", target_dir))?;
        std::fs::create_dir_all(&target_dir)
            .with_context(|| format!("Failed to recreate opaque directory {:?}", target_dir))?;
    }
    Ok(())
}

pub(super) fn apply_whiteout(dest: &Path, whiteout_path: &Path, deleted_name: &str) -> Result<()> {
    let mut deleted = Path::new(deleted_name).components();
    let (Some(Component::Normal(name)), None) = (deleted.next(), deleted.next()) else {
        anyhow::bail!("Refused layer whiteout name {:?}", deleted_name);
    };
    let parent = whiteout_path.parent().unwrap_or_else(|| Path::new(""));
    let target = resolve_directory_within(dest, parent)?.join(name);

    let Ok(metadata) = std::fs::symlink_metadata(&target) else {
        return Ok(());
    };
    if metadata.is_dir() {
        let _ = std::fs::remove_dir_all(&target);
    } else {
        let _ = std::fs::remove_file(&target);
    }

    Ok(())
}
