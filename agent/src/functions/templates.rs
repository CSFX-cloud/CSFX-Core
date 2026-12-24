use anyhow::{ensure, Context, Result};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::Instant;
use tracing::warn;

const TEMPLATE_DIR: &str = "/var/lib/csfx-agent/function-snapshots";
const PARTIAL_SUFFIX: &str = "partial";
const MAX_TEMPLATES: usize = 8;

#[derive(Default)]
struct Known {
    ready: HashMap<String, Instant>,
    building: Option<String>,
}

pub struct Templates {
    directory: PathBuf,
    known: Mutex<Known>,
}

impl Templates {
    pub fn new() -> Self {
        Self::in_directory(PathBuf::from(TEMPLATE_DIR))
    }

    fn in_directory(directory: PathBuf) -> Self {
        remove(&directory);
        Self {
            directory,
            known: Mutex::default(),
        }
    }

    fn known(&self) -> MutexGuard<'_, Known> {
        self.known
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn path(&self, key: &str) -> PathBuf {
        self.directory.join(key)
    }

    pub fn find(&self, key: &str) -> Option<PathBuf> {
        let mut known = self.known();
        *known.ready.get_mut(key)? = Instant::now();
        Some(self.path(key))
    }

    pub fn discard(&self, key: &str) {
        self.known().ready.remove(key);
        remove(&self.path(key));
    }

    pub fn begin(&self, key: &str) -> Option<Build<'_>> {
        let mut known = self.known();
        if known.building.is_some() || known.ready.contains_key(key) {
            return None;
        }
        known.building = Some(key.to_string());
        Some(Build {
            templates: self,
            key: key.to_string(),
        })
    }

    fn publish(&self, key: &str) {
        let evicted = {
            let mut known = self.known();
            known.ready.insert(key.to_string(), Instant::now());
            let oldest = known
                .ready
                .iter()
                .min_by_key(|(_, used)| **used)
                .map(|(key, _)| key.clone());
            oldest.filter(|_| known.ready.len() > MAX_TEMPLATES)
        };
        if let Some(key) = evicted {
            self.discard(&key);
        }
    }
}

pub struct Build<'a> {
    templates: &'a Templates,
    key: String,
}

impl Build<'_> {
    pub fn directory(&self) -> Result<PathBuf> {
        let partial = self.partial();
        std::fs::create_dir_all(&partial)
            .with_context(|| format!("Failed to create the snapshot directory {partial:?}"))?;
        Ok(partial)
    }

    fn partial(&self) -> PathBuf {
        self.templates
            .path(&format!("{}.{PARTIAL_SUFFIX}", self.key))
    }

    pub fn finish(self) -> Result<()> {
        let target = self.templates.path(&self.key);
        ensure!(!target.exists(), "snapshot {target:?} exists already");
        std::fs::rename(self.partial(), &target)
            .with_context(|| format!("Failed to publish the snapshot {target:?}"))?;
        self.templates.publish(&self.key);
        Ok(())
    }
}

impl Drop for Build<'_> {
    fn drop(&mut self) {
        remove(&self.partial());
        self.templates.known().building = None;
    }
}

fn remove(directory: &Path) {
    match std::fs::remove_dir_all(directory) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            warn!(path = ?directory, error = %e, "Failed to remove function snapshots");
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn templates() -> Templates {
        let name = format!("csfx-templates-{}", uuid::Uuid::new_v4());
        Templates::in_directory(std::env::temp_dir().join(name))
    }

    fn build(templates: &Templates, key: &str) {
        let build = templates.begin(key).unwrap();
        std::fs::write(build.directory().unwrap().join("vm.state"), key).unwrap();
        build.finish().unwrap();
    }

    #[test]
    fn snapshots_become_visible_only_when_complete() {
        let templates = templates();
        let first = templates.begin("a").unwrap();
        let partial = first.directory().unwrap();
        assert!(templates.begin("b").is_none());
        assert!(templates.find("a").is_none());
        drop(first);
        assert!(!partial.exists());

        build(&templates, "a");
        assert!(templates.begin("a").is_none());
        assert!(templates.find("a").unwrap().join("vm.state").exists());
        templates.discard("a");
        assert!(templates.find("a").is_none());
        remove(&templates.directory);
    }

    #[test]
    fn the_least_recently_used_snapshot_is_evicted() {
        let templates = templates();
        for index in 0..MAX_TEMPLATES {
            build(&templates, &index.to_string());
        }
        templates.find("0").unwrap();
        build(&templates, "new");
        assert!(templates.find("0").is_some());
        assert!(templates.find("1").is_none());
        assert!(!templates.path("1").exists());
        remove(&templates.directory);
    }
}
