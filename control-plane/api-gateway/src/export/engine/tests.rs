use serde_json::{json, Value};
use std::path::{Path, PathBuf};

use super::*;
use crate::export::{
    crypto::CryptoError,
    manifest::{sha256_hex, ScopeKind},
};

const PASSPHRASE: &str = "correct horse battery";
const FIRST: &str = "config/first.json";
const SECOND: &str = "config/second.json";

struct Storage(PathBuf);

impl Storage {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!("csfx-engine-{}", Uuid::new_v4())))
    }

    fn target(&self, passphrase: Option<&str>) -> Target {
        Target {
            sink: Sink::Local(self.0.clone()),
            passphrase: passphrase.map(str::to_string),
        }
    }

    fn path(&self, export_id: Uuid, name: &str) -> PathBuf {
        self.0.join(export_id.to_string()).join(name)
    }

    async fn export(&self, passphrase: Option<&str>, base: Option<Manifest>) -> Manifest {
        let mut exporter = Exporter::new(Uuid::new_v4(), self.target(passphrase), base).unwrap();
        for name in [FIRST, SECOND] {
            let content = name.as_bytes().to_vec();
            exporter
                .add_bytes(name.to_string(), "table", None, content)
                .await
                .unwrap();
        }
        let scope = Scope {
            kind: ScopeKind::Config,
            id: None,
        };
        exporter.finish("m1".to_string(), scope).await.unwrap()
    }

    fn edit_manifest(&self, export_id: Uuid, edit: impl FnOnce(&mut Value)) {
        let path = self.path(export_id, MANIFEST_NAME);
        let mut manifest = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        edit(&mut manifest);
        std::fs::write(path, serde_json::to_vec(&manifest).unwrap()).unwrap();
    }

    fn downgrade_to_unsigned(&self, export_id: Uuid, key: &ExportKey) {
        let sealed = [FIRST, SECOND].map(|name| key.encrypt(name.as_bytes(), b"").unwrap());
        for (name, bytes) in [FIRST, SECOND].iter().zip(&sealed) {
            std::fs::write(self.path(export_id, name), bytes).unwrap();
        }
        std::fs::remove_file(self.path(export_id, SIGNATURE_NAME)).unwrap();
        self.edit_manifest(export_id, |manifest| {
            manifest["format"] = json!(1);
            for (index, bytes) in sealed.iter().enumerate() {
                manifest["artifacts"][index]["sha256"] = json!(sha256_hex(bytes));
            }
        });
    }

    async fn open(&self, export_id: Uuid, allow_unverified: bool) -> Result<Reader, ExportError> {
        let target = self.target(Some(PASSPHRASE));
        Reader::open(target, export_id, None, allow_unverified).await
    }
}

impl Drop for Storage {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}

fn swap(first: &Path, second: &Path) {
    let content = std::fs::read(first).unwrap();
    std::fs::copy(second, first).unwrap();
    std::fs::write(second, content).unwrap();
}

#[tokio::test]
async fn unencrypted_manifest_needs_confirmation_when_a_passphrase_is_known() {
    let storage = Storage::new();
    let id = storage.export(None, None).await.export_id;
    assert!(matches!(
        storage.open(id, false).await,
        Err(ExportError::Unverified)
    ));
    let reader = storage.open(id, true).await.unwrap();
    assert_eq!(reader.bytes(FIRST).await.unwrap(), FIRST.as_bytes());
    let plain = Reader::open(storage.target(None), id, None, false).await;
    assert!(plain.is_ok());
}

#[tokio::test]
async fn changed_manifest_is_rejected_even_with_confirmation() {
    let storage = Storage::new();
    let id = storage.export(Some(PASSPHRASE), None).await.export_id;
    assert!(storage.open(id, false).await.is_ok());
    storage.edit_manifest(id, |manifest| manifest["scope"]["kind"] = json!("full"));
    for allow_unverified in [false, true] {
        assert!(matches!(
            storage.open(id, allow_unverified).await,
            Err(ExportError::Crypto(CryptoError::Signature))
        ));
    }
    std::fs::remove_file(storage.path(id, SIGNATURE_NAME)).unwrap();
    assert!(storage.open(id, true).await.is_err());
}

#[tokio::test]
async fn swapped_artifacts_are_rejected() {
    let storage = Storage::new();
    let id = storage.export(Some(PASSPHRASE), None).await.export_id;
    swap(&storage.path(id, FIRST), &storage.path(id, SECOND));
    let reader = storage.open(id, false).await.unwrap();
    assert!(reader.bytes(FIRST).await.is_err());
}

#[tokio::test]
async fn export_without_signature_format_needs_confirmation() {
    let storage = Storage::new();
    let manifest = storage.export(Some(PASSPHRASE), None).await;
    let id = manifest.export_id;
    let key = ExportKey::open(PASSPHRASE, manifest.encryption.as_ref().unwrap()).unwrap();
    storage.downgrade_to_unsigned(id, &key);
    assert!(matches!(
        storage.open(id, false).await,
        Err(ExportError::Unverified)
    ));
    let reader = storage.open(id, true).await.unwrap();
    assert_eq!(reader.bytes(SECOND).await.unwrap(), SECOND.as_bytes());
}

#[tokio::test]
async fn signed_incremental_export_rejects_a_replaced_base() {
    let storage = Storage::new();
    let base = storage.export(Some(PASSPHRASE), None).await;
    let base_id = base.export_id;
    let delta = storage.export(Some(PASSPHRASE), Some(base)).await;
    assert_eq!(delta.artifacts[0].base_export, Some(base_id));
    let reader = storage.open(delta.export_id, true).await.unwrap();
    assert_eq!(reader.bytes(FIRST).await.unwrap(), FIRST.as_bytes());

    storage.edit_manifest(base_id, |manifest| manifest["encryption"] = Value::Null);
    assert!(matches!(
        reader.bytes(FIRST).await,
        Err(ExportError::Unverified)
    ));
}
