use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt;
use uuid::Uuid;

use super::crypto::EncryptionInfo;

pub const MANIFEST_NAME: &str = "manifest.json";
pub const SIGNATURE_NAME: &str = "manifest.json.hmac";
const FORMAT_VERSION: u32 = 2;
const UNSIGNED_FORMAT_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScopeKind {
    Config,
    Full,
    ResourceGroup,
    Workload,
    Volume,
    Bucket,
}

impl ScopeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Config => "config",
            Self::Full => "full",
            Self::ResourceGroup => "resource_group",
            Self::Workload => "workload",
            Self::Volume => "volume",
            Self::Bucket => "bucket",
        }
    }

    pub fn needs_id(self) -> bool {
        !matches!(self, Self::Config | Self::Full)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackupKind {
    #[default]
    Full,
    Incremental,
}

impl BackupKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Incremental => "incremental",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scope {
    pub kind: ScopeKind,
    pub id: Option<Uuid>,
}

impl fmt::Display for Scope {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.kind.as_str())?;
        match self.id {
            Some(id) => write!(formatter, " {id}"),
            None => Ok(()),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Artifact {
    pub name: String,
    pub kind: String,
    pub source_id: Option<Uuid>,
    pub bytes: u64,
    pub sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_export: Option<Uuid>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Manifest {
    pub format: u32,
    pub csfx_version: String,
    pub schema_migration: String,
    pub export_id: Uuid,
    pub created_at: DateTime<Utc>,
    pub scope: Scope,
    #[serde(default)]
    pub kind: BackupKind,
    #[serde(default)]
    pub parent_export_id: Option<Uuid>,
    pub consistency: String,
    pub encryption: Option<EncryptionInfo>,
    pub artifacts: Vec<Artifact>,
}

impl Manifest {
    pub fn new(
        export_id: Uuid,
        schema_migration: String,
        scope: Scope,
        parent_export_id: Option<Uuid>,
        encryption: Option<EncryptionInfo>,
        artifacts: Vec<Artifact>,
    ) -> Self {
        Self {
            format: FORMAT_VERSION,
            csfx_version: env!("CARGO_PKG_VERSION").to_string(),
            schema_migration,
            export_id,
            created_at: Utc::now(),
            scope,
            kind: if parent_export_id.is_some() {
                BackupKind::Incremental
            } else {
                BackupKind::Full
            },
            parent_export_id,
            consistency: "crash".to_string(),
            encryption,
            artifacts,
        }
    }

    pub fn supported_format(&self) -> bool {
        matches!(self.format, FORMAT_VERSION | UNSIGNED_FORMAT_VERSION)
    }

    pub fn predates_signatures(&self) -> bool {
        self.format == UNSIGNED_FORMAT_VERSION
    }

    pub fn artifact_context(&self, name: &str) -> Vec<u8> {
        if self.predates_signatures() {
            return Vec::new();
        }
        artifact_context(self.export_id, name)
    }

    pub fn artifact(&self, name: &str) -> Option<&Artifact> {
        self.artifacts.iter().find(|artifact| artifact.name == name)
    }
}

pub fn artifact_context(export_id: Uuid, name: &str) -> Vec<u8> {
    format!("{export_id}/{name}").into_bytes()
}

pub fn hex(digest: &[u8]) -> String {
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_known_vector() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn manifest_round_trips() {
        let manifest = Manifest::new(
            Uuid::new_v4(),
            "m1".to_string(),
            Scope {
                kind: ScopeKind::Config,
                id: None,
            },
            None,
            None,
            vec![Artifact {
                name: "config/role.json".to_string(),
                kind: "table".to_string(),
                source_id: None,
                bytes: 2,
                sha256: sha256_hex(b"[]"),
                content_sha256: None,
                base_export: None,
            }],
        );
        let parsed: Manifest =
            serde_json::from_slice(&serde_json::to_vec(&manifest).unwrap()).unwrap();
        assert_eq!(parsed.export_id, manifest.export_id);
        assert_eq!(parsed.scope.kind, ScopeKind::Config);
        assert!(parsed.supported_format());
        assert_eq!(parsed.kind, BackupKind::Full);
    }

    #[test]
    fn parent_makes_manifest_incremental() {
        let parent = Uuid::new_v4();
        let scope = Scope {
            kind: ScopeKind::Config,
            id: None,
        };
        let manifest = Manifest::new(
            Uuid::new_v4(),
            "m1".to_string(),
            scope,
            Some(parent),
            None,
            vec![],
        );
        assert_eq!(manifest.kind, BackupKind::Incremental);
        assert_eq!(manifest.parent_export_id, Some(parent));
    }

    #[test]
    fn legacy_manifest_defaults_to_full() {
        let legacy = serde_json::json!({
            "format": 1, "csfx_version": "0", "schema_migration": "m", "export_id": Uuid::nil(),
            "created_at": "2026-11-18T00:00:00Z", "scope": {"kind": "config", "id": null},
            "consistency": "crash", "encryption": null, "artifacts": []
        });
        let parsed: Manifest = serde_json::from_value(legacy).unwrap();
        assert_eq!(parsed.kind, BackupKind::Full);
        assert!(parsed.parent_export_id.is_none());
        assert!(parsed.supported_format() && parsed.predates_signatures());
    }
}
