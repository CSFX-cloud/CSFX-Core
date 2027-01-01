use uuid::Uuid;

use super::{
    crypto::{EncryptionInfo, ExportKey},
    manifest::{Artifact, Manifest, Scope, MANIFEST_NAME, SIGNATURE_NAME},
    pipeline,
    sink::Sink,
    target::Target,
    ByteStream, ExportError,
};

pub struct Exporter {
    pub export_id: Uuid,
    sink: Sink,
    key: Option<ExportKey>,
    pub encryption: Option<EncryptionInfo>,
    artifacts: Vec<Artifact>,
    base: Option<Manifest>,
}

impl Exporter {
    pub fn new(
        export_id: Uuid,
        target: Target,
        base: Option<Manifest>,
    ) -> Result<Self, ExportError> {
        let (key, encryption) = match target.passphrase.as_deref() {
            Some(passphrase) => {
                let (key, info) = ExportKey::create(passphrase)?;
                (Some(key), Some(info))
            }
            None => (None, None),
        };
        Ok(Self {
            export_id,
            sink: target.sink,
            key,
            encryption,
            artifacts: Vec::new(),
            base,
        })
    }

    pub async fn add_stream(
        &mut self,
        name: String,
        kind: &str,
        source_id: Option<Uuid>,
        source: ByteStream,
    ) -> Result<(), ExportError> {
        let previous = self.previous(&name);
        let unchanged = previous
            .as_ref()
            .and_then(|(_, artifact)| artifact.content_sha256.as_deref());
        let stored = pipeline::store(
            &self.sink,
            self.export_id,
            &name,
            self.key.as_ref(),
            source,
            unchanged,
        )
        .await?;
        let mut artifact = Artifact {
            name,
            kind: kind.to_string(),
            source_id,
            bytes: stored.bytes,
            sha256: stored.sha256,
            content_sha256: Some(stored.content_sha256),
            base_export: None,
        };
        if let (true, Some((holder, previous))) = (stored.reused, previous) {
            artifact.bytes = previous.bytes;
            artifact.sha256 = previous.sha256;
            artifact.base_export = Some(holder);
        }
        self.artifacts.push(artifact);
        Ok(())
    }

    fn previous(&self, name: &str) -> Option<(Uuid, Artifact)> {
        let base = self.base.as_ref()?;
        let artifact = base.artifact(name)?;
        let holder = artifact.base_export.unwrap_or(base.export_id);
        Some((holder, artifact.clone()))
    }

    pub async fn add_bytes(
        &mut self,
        name: String,
        kind: &str,
        source_id: Option<Uuid>,
        bytes: Vec<u8>,
    ) -> Result<(), ExportError> {
        self.add_stream(name, kind, source_id, pipeline::once(bytes))
            .await
    }

    pub async fn finish(
        self,
        schema_migration: String,
        scope: Scope,
    ) -> Result<Manifest, ExportError> {
        let manifest = Manifest::new(
            self.export_id,
            schema_migration,
            scope,
            self.base.map(|base| base.export_id),
            self.encryption,
            self.artifacts,
        );
        let encoded = serde_json::to_vec_pretty(&manifest)?;
        if let Some(key) = &self.key {
            let signature = key.sign_manifest(&encoded);
            self.sink
                .write(self.export_id, SIGNATURE_NAME, signature.into())
                .await?;
        }
        self.sink
            .write(self.export_id, MANIFEST_NAME, encoded.into())
            .await?;
        Ok(manifest)
    }
}

pub struct Reader {
    sink: Sink,
    key: Option<ExportKey>,
    passphrase: Option<String>,
    signed: bool,
    pub manifest: Manifest,
}

async fn authenticate(
    sink: &Sink,
    key: &ExportKey,
    manifest: &Manifest,
    encoded: &[u8],
    allow_unverified: bool,
) -> Result<bool, ExportError> {
    if manifest.predates_signatures() {
        return if allow_unverified {
            Ok(false)
        } else {
            Err(ExportError::Unverified)
        };
    }
    let source = sink.open(manifest.export_id, SIGNATURE_NAME).await?;
    key.verify_manifest(encoded, &pipeline::collect(source).await?)?;
    Ok(true)
}

impl Reader {
    pub async fn open(
        target: Target,
        export_id: Uuid,
        passphrase: Option<String>,
        allow_unverified: bool,
    ) -> Result<Self, ExportError> {
        let source = target.sink.open(export_id, MANIFEST_NAME).await?;
        let encoded = pipeline::collect(source).await?;
        let manifest: Manifest = serde_json::from_slice(&encoded)?;
        if !manifest.supported_format() || manifest.export_id != export_id {
            return Err(ExportError::UnsupportedFormat);
        }
        let passphrase = passphrase.or(target.passphrase);
        let key = match (&manifest.encryption, &passphrase) {
            (None, Some(_)) if !allow_unverified => return Err(ExportError::Unverified),
            (None, _) => None,
            (Some(_), None) => return Err(ExportError::PassphraseRequired),
            (Some(info), Some(passphrase)) => Some(ExportKey::open(passphrase, info)?),
        };
        let signed = match &key {
            Some(key) => {
                authenticate(&target.sink, key, &manifest, &encoded, allow_unverified).await?
            }
            None => false,
        };
        Ok(Self {
            sink: target.sink,
            key,
            passphrase,
            signed,
            manifest,
        })
    }

    pub fn artifact(&self, name: &str) -> Result<&Artifact, ExportError> {
        self.manifest
            .artifact(name)
            .ok_or_else(|| ExportError::MissingArtifact(name.to_string()))
    }

    pub async fn stream(&self, name: &str) -> Result<ByteStream, ExportError> {
        let artifact = self.artifact(name)?;
        let Some(holder) = artifact.base_export else {
            return self.stream_stored(name, &artifact.sha256).await;
        };
        let target = Target {
            sink: self.sink.clone(),
            passphrase: self.passphrase.clone(),
        };
        Reader::open(target, holder, None, !self.signed)
            .await?
            .stream_stored(name, &artifact.sha256)
            .await
    }

    async fn stream_stored(&self, name: &str, sha256: &str) -> Result<ByteStream, ExportError> {
        let source = self.sink.open(self.manifest.export_id, name).await?;
        Ok(pipeline::verified(
            source,
            self.key
                .as_ref()
                .map(|key| key.decryptor(&self.manifest.artifact_context(name))),
            sha256.to_string(),
            name.to_string(),
        ))
    }

    pub async fn bytes(&self, name: &str) -> Result<Vec<u8>, ExportError> {
        pipeline::collect(self.stream(name).await?).await
    }
}

#[cfg(test)]
mod tests;
