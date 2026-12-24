use std::collections::{HashMap, HashSet};
use std::io::{Cursor, Read, Seek, Write};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;
use zip::{result::ZipError, write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};

const MAX_FILE_BYTES: u64 = 128 * 1024;
const MAX_TOTAL_BYTES: usize = 2 * 1024 * 1024;
const MAX_FILES: usize = 200;
const MAX_PATH_LENGTH: usize = 255;
const DEFAULT_FILE_MODE: u32 = 0o644;
const DEPENDENCY_DIRS: [&str; 3] = ["node_modules", "site-packages", "__pycache__"];

#[derive(Debug, Error)]
pub enum SourceError {
    #[error("the stored function code is not a readable zip file")]
    Archive(#[from] ZipError),
    #[error("the function code could not be written")]
    Write(#[from] std::io::Error),
    #[error("{0} is not a valid file name")]
    Path(String),
    #[error("{0} is listed twice")]
    Duplicate(String),
    #[error("the function needs at least one file")]
    Empty,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceFile {
    pub path: String,
    pub content: String,
}

#[derive(Debug, Serialize)]
pub struct Source {
    pub files: Vec<SourceFile>,
    pub other_files: usize,
}

#[derive(Debug, Deserialize)]
pub struct SourceChanges {
    pub base_version_id: Option<Uuid>,
    pub files: Vec<SourceFile>,
    #[serde(default)]
    pub removed: HashSet<String>,
}

fn is_dependency(path: &str) -> bool {
    path.split('/')
        .any(|part| DEPENDENCY_DIRS.contains(&part) || part.ends_with(".dist-info"))
}

fn is_valid_path(path: &str) -> bool {
    path.len() <= MAX_PATH_LENGTH
        && !path.contains(['\\', '\0'])
        && path
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

fn read_text(
    archive: &mut ZipArchive<impl Read + Seek>,
    path: &str,
) -> Result<Option<String>, ZipError> {
    let mut bytes = Vec::new();
    archive
        .by_name(path)?
        .take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_FILE_BYTES || bytes.contains(&0) {
        return Ok(None);
    }
    Ok(String::from_utf8(bytes).ok())
}

pub fn read(code: &[u8]) -> Result<Source, SourceError> {
    let mut archive = ZipArchive::new(Cursor::new(code))?;
    let mut paths = archive
        .file_names()
        .map(|path| path.map(|path| path.into_owned()))
        .collect::<Result<Vec<_>, _>>()?;
    paths.retain(|path| !path.ends_with('/'));
    let total = paths.len();
    paths.retain(|path| !is_dependency(path) && is_valid_path(path));
    paths.sort_by_key(|path| (path.matches('/').count(), path.clone()));
    let mut files = Vec::new();
    let mut remaining = MAX_TOTAL_BYTES;
    for path in paths.into_iter().take(MAX_FILES) {
        let Some(content) = read_text(&mut archive, &path)? else {
            continue;
        };
        if content.len() > remaining {
            break;
        }
        remaining -= content.len();
        files.push(SourceFile { path, content });
    }
    Ok(Source {
        other_files: total - files.len(),
        files,
    })
}

fn changed_paths(changes: &SourceChanges) -> Result<HashSet<&str>, SourceError> {
    let mut paths = HashSet::new();
    for SourceFile { path, .. } in &changes.files {
        if !is_valid_path(path) {
            return Err(SourceError::Path(path.clone()));
        }
        if !paths.insert(path.as_str()) {
            return Err(SourceError::Duplicate(path.clone()));
        }
    }
    Ok(paths)
}

fn copy_unchanged(
    base: &[u8],
    replaced: &HashSet<&str>,
    removed: &HashSet<String>,
    target: &mut ZipWriter<Cursor<Vec<u8>>>,
) -> Result<HashMap<String, u32>, SourceError> {
    let mut archive = ZipArchive::new(Cursor::new(base))?;
    let mut modes = HashMap::new();
    for index in 0..archive.len() {
        let entry = archive.by_index_raw(index)?;
        let name = entry.name()?.into_owned();
        if replaced.contains(name.as_str()) {
            modes.insert(name, entry.unix_mode().unwrap_or(DEFAULT_FILE_MODE));
        } else if !removed.contains(&name) {
            target.raw_copy_file(entry)?;
        }
    }
    Ok(modes)
}

pub fn build(base: Option<&[u8]>, changes: &SourceChanges) -> Result<Vec<u8>, SourceError> {
    let replaced = changed_paths(changes)?;
    let mut target = ZipWriter::new(Cursor::new(Vec::new()));
    let modes = match base {
        Some(base) => copy_unchanged(base, &replaced, &changes.removed, &mut target)?,
        None => HashMap::new(),
    };
    for SourceFile { path, content } in &changes.files {
        let mode = modes.get(path).copied().unwrap_or(DEFAULT_FILE_MODE);
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .unix_permissions(mode);
        target.start_file(path.as_str(), options)?;
        target.write_all(content.as_bytes())?;
    }
    let code = target.finish()?.into_inner();
    if ZipArchive::new(Cursor::new(&code))?.is_empty() {
        return Err(SourceError::Empty);
    }
    Ok(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn changes(files: &[(&str, &str)], removed: &[&str]) -> SourceChanges {
        SourceChanges {
            base_version_id: None,
            files: files
                .iter()
                .map(|(path, content)| SourceFile {
                    path: path.to_string(),
                    content: content.to_string(),
                })
                .collect(),
            removed: removed.iter().map(|path| path.to_string()).collect(),
        }
    }

    fn archive(entries: &[(&str, &[u8], u32)]) -> Vec<u8> {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        for (path, content, mode) in entries {
            let options = SimpleFileOptions::default().unix_permissions(*mode);
            writer.start_file(*path, options).unwrap();
            writer.write_all(content).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }

    #[test]
    fn edits_keep_dependencies_and_file_modes() {
        let base = archive(&[
            ("index.js", b"old", 0o644),
            ("run.sh", b"#!/bin/sh", 0o755),
            ("gone.js", b"x", 0o644),
            ("bin/tool", b"\x7fELF\0\xff", 0o755),
            ("node_modules/a/index.js", b"dependency", 0o644),
        ]);
        let shown = read(&base).unwrap();
        let paths: Vec<_> = shown.files.iter().map(|file| file.path.as_str()).collect();
        assert_eq!(paths, ["gone.js", "index.js", "run.sh"]);
        assert_eq!(shown.other_files, 2);

        let edit = changes(
            &[("index.js", "new"), ("run.sh", "#!/bin/bash")],
            &["gone.js"],
        );
        let edited = build(Some(&base), &edit).unwrap();
        let mut archive = ZipArchive::new(Cursor::new(edited.as_slice())).unwrap();
        assert_eq!(archive.len(), 4);
        for (path, content, mode) in [
            ("index.js", b"new".as_slice(), 0o644),
            ("run.sh", b"#!/bin/bash", 0o755),
            ("bin/tool", b"\x7fELF\0\xff", 0o755),
            ("node_modules/a/index.js", b"dependency", 0o644),
        ] {
            let mut entry = archive.by_name(path).unwrap();
            let mut stored = Vec::new();
            entry.read_to_end(&mut stored).unwrap();
            assert_eq!(stored, content, "{path}");
            assert_eq!(entry.unix_mode().unwrap() & 0o777, mode, "{path}");
        }
    }

    #[test]
    fn unsafe_repeated_or_missing_files_are_refused() {
        for path in [
            "",
            "/etc/passwd",
            "../a.js",
            "a//b.js",
            "a\\b.js",
            "a/./b",
            "a/",
        ] {
            assert!(
                build(None, &changes(&[(path, "x")], &[])).is_err(),
                "{path}"
            );
        }
        assert!(build(None, &changes(&[("a.js", "1"), ("a.js", "2")], &[])).is_err());
        assert!(build(None, &changes(&[], &[])).is_err());
        assert!(build(None, &changes(&[("lib/a.js", "1")], &[])).is_ok());
    }

    #[test]
    fn large_and_binary_files_are_not_opened() {
        let large = vec![b'a'; MAX_FILE_BYTES as usize + 1];
        let base = archive(&[
            ("large.js", &large, 0o644),
            ("latin.txt", b"\xe4", 0o644),
            ("a.js", b"1", 0o644),
        ]);
        let shown = read(&base).unwrap();
        assert_eq!(shown.files.len(), 1);
        assert_eq!(shown.other_files, 2);
        assert!(read(b"PK\x03\x04code").is_err());
    }
}
