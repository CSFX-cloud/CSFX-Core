use anyhow::{Context, Result};
use futures_util::StreamExt;
use oci_client::client::{ClientConfig, ClientProtocol};
use oci_client::manifest::{OciDescriptor, OciImageManifest};
use oci_client::secrets::RegistryAuth;
use oci_client::{Client, Reference};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tokio::io::{AsyncWrite, AsyncWriteExt};
use tracing::{debug, info, warn};

use super::site_registry::{SiteRegistry, SITE_IMAGE_HOST};
use image::{
    build_ext4_image, create_guest_root_dirs, guest_init_binary_version, install_guest_init,
};
use layers::extract_layer;
use ownership::Ownership;
use runtime_spec::write_runtime_config;

mod image;
pub mod layers;
pub mod ownership;
mod runtime_spec;

const DOCKER_HUB_REGISTRY: &str = "docker.io";
const CONTAINER_BUNDLE_DIR: &str = "csfx-bundle";
const CONTAINER_ROOTFS_DIR: &str = "rootfs";

pub(crate) const ROOTFS_CACHE_DIR: &str = "/var/lib/csfx-agent/rootfs";
const ROOTFS_SIZE_MB: u64 = 2048;
const MAX_LAYER_COUNT: usize = 128;
const MAX_COMPRESSED_IMAGE_BYTES: u64 = ROOTFS_SIZE_MB * 1024 * 1024;
const MAX_UNPACKED_IMAGE_BYTES: u64 = ROOTFS_SIZE_MB * 1024 * 1024;
const MAX_CONFIG_BYTES: i64 = 1024 * 1024;
const SOURCE_KEY_BYTES: usize = 8;
const DIGEST_CACHE_TTL: Duration = Duration::from_secs(120);
const GUEST_INIT_BINARY_PATH: &str = "/var/lib/csfx-agent/csfx-guest-init";
const GZIP_LAYER_MEDIA_TYPES: &[&str] = &[
    "application/vnd.oci.image.layer.v1.tar+gzip",
    "application/vnd.docker.image.rootfs.diff.tar.gzip",
];
const WHITEOUT_PREFIX: &str = ".wh.";
const WHITEOUT_OPAQUE_MARKER: &str = ".wh..wh..opq";

fn build_lock(cache_key: &str) -> Arc<tokio::sync::Mutex<()>> {
    static LOCKS: OnceLock<Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>> = OnceLock::new();
    let mut locks = LOCKS
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    locks.entry(cache_key.to_string()).or_default().clone()
}

fn digest_cache() -> &'static Mutex<HashMap<String, (String, Instant)>> {
    static CACHE: OnceLock<Mutex<HashMap<String, (String, Instant)>>> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

fn cached_digest(reference: &str) -> Option<String> {
    let cache = digest_cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let (digest, stored_at) = cache.get(reference)?;
    (stored_at.elapsed() < DIGEST_CACHE_TTL).then(|| digest.clone())
}

fn store_digest(reference: &str, digest: &str) {
    digest_cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(reference.to_string(), (digest.to_string(), Instant::now()));
}

const GROUP_REPOSITORY_PREFIX: &str = "rg-";

struct ResolvedImage {
    reference: Reference,
    use_site_credentials: bool,
}

fn resolve_reference(
    image: &str,
    mirror: Option<&str>,
    site_registry: Option<&SiteRegistry>,
) -> Result<ResolvedImage> {
    let reference: Reference = image.parse().context("Invalid image reference")?;
    if reference.registry() == SITE_IMAGE_HOST {
        let site_registry =
            site_registry.context("Site registry endpoint is not configured on this node")?;
        return Ok(ResolvedImage {
            reference: site_registry.resolve(&reference)?,
            use_site_credentials: true,
        });
    }
    if site_registry.is_some_and(|site| reference.registry() == site.endpoint()) {
        if !reference.repository().starts_with(GROUP_REPOSITORY_PREFIX) {
            anyhow::bail!("The site registry endpoint only serves resource group repositories");
        }
        return Ok(ResolvedImage {
            reference,
            use_site_credentials: true,
        });
    }
    let reference = mirror_reference(reference, mirror)?;
    Ok(ResolvedImage {
        reference,
        use_site_credentials: false,
    })
}

fn mirror_reference(reference: Reference, mirror: Option<&str>) -> Result<Reference> {
    let Some(mirror) = mirror else {
        return Ok(reference);
    };
    if reference.registry() != DOCKER_HUB_REGISTRY {
        return Ok(reference);
    }

    let tag_or_digest = match (reference.tag(), reference.digest()) {
        (_, Some(digest)) => format!("@{digest}"),
        (Some(tag), None) => format!(":{tag}"),
        (None, None) => String::new(),
    };
    let mirrored = format!("{mirror}/{}{tag_or_digest}", reference.repository());
    mirrored.parse().context("Invalid mirrored image reference")
}

async fn auth_for(
    image: &ResolvedImage,
    site_registry: Option<&SiteRegistry>,
) -> Result<RegistryAuth> {
    match site_registry {
        Some(site) if image.use_site_credentials => site.auth(image.reference.repository()).await,
        _ => Ok(RegistryAuth::Anonymous),
    }
}

fn source_key(reference: &Reference) -> String {
    let source = format!("{}/{}", reference.registry(), reference.repository());
    Sha256::digest(source.as_bytes())[..SOURCE_KEY_BYTES]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn is_missing_image(error: &anyhow::Error) -> bool {
    let text = format!("{error:#}").to_lowercase();
    text.contains("manifest unknown") || text.contains("name unknown")
}

fn cached_rootfs(
    reference: &Reference,
    guest_init_version: &str,
    error: anyhow::Error,
) -> Result<PathBuf> {
    if is_missing_image(&error) {
        return Err(error);
    }
    let cache_dir = Path::new(ROOTFS_CACHE_DIR);
    let source = source_key(reference);
    let pinned = reference.digest().map(|digest| {
        let digest = digest.trim_start_matches("sha256:");
        cache_dir.join(format!("{source}-{digest}-{guest_init_version}.ext4"))
    });
    let found = pinned
        .filter(|path| path.exists())
        .or_else(|| latest_cached(cache_dir, &source, guest_init_version));
    match found {
        Some(path) => {
            warn!(image = %reference.whole(), path = ?path, error = %error, "Registry unreachable, using cached rootfs image");
            Ok(path)
        }
        None => Err(error),
    }
}

fn latest_cached(cache_dir: &Path, source: &str, guest_init_version: &str) -> Option<PathBuf> {
    let prefix = format!("{source}-");
    let suffix = format!("-{guest_init_version}.ext4");
    std::fs::read_dir(cache_dir)
        .ok()?
        .filter_map(Result::ok)
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name.starts_with(&prefix) && name.ends_with(&suffix)
        })
        .filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.path())))
        .max_by_key(|(modified, _)| *modified)
        .map(|(_, path)| path)
}

pub struct RootfsBuilder {
    client: Client,
    registry_mirror: Option<String>,
    site_registry: Option<SiteRegistry>,
}

impl RootfsBuilder {
    pub fn new(site_registry: Option<SiteRegistry>) -> Self {
        let registry_mirror = std::env::var("CSFX_REGISTRY_MIRROR")
            .ok()
            .filter(|value| !value.is_empty());

        let protocol = match &registry_mirror {
            Some(mirror) => ClientProtocol::HttpsExcept(vec![mirror.clone()]),
            None => ClientProtocol::Https,
        };

        Self {
            client: Client::new(ClientConfig {
                protocol,
                extra_root_certificates: site_registry
                    .iter()
                    .filter_map(SiteRegistry::cluster_ca)
                    .collect(),
                ..Default::default()
            }),
            registry_mirror,
            site_registry,
        }
    }

    async fn authorize(&self, image: &ResolvedImage) -> Result<(RegistryAuth, String)> {
        let auth = auth_for(image, self.site_registry.as_ref()).await?;
        let digest = self.resolve_digest(&image.reference, &auth).await?;
        Ok((auth, digest))
    }

    async fn resolve_digest(&self, reference: &Reference, auth: &RegistryAuth) -> Result<String> {
        if let Some(digest) = reference.digest() {
            self.client
                .fetch_manifest_digest(reference, auth)
                .await
                .context("Failed to verify access to the pinned image")?;
            return Ok(digest.to_string());
        }
        let key = reference.whole();
        if let Some(digest) = cached_digest(&key) {
            return Ok(digest);
        }
        let (_, digest) = self
            .client
            .pull_manifest(reference, auth)
            .await
            .context("Failed to resolve image manifest")?;
        store_digest(&key, &digest);
        Ok(digest)
    }

    pub async fn ensure_rootfs(&self, image: &str) -> Result<PathBuf> {
        let resolved = resolve_reference(
            image,
            self.registry_mirror.as_deref(),
            self.site_registry.as_ref(),
        )?;
        let guest_init_version = guest_init_binary_version().await?;
        let (auth, digest) = match self.authorize(&resolved).await {
            Ok(authorized) => authorized,
            Err(error) => return cached_rootfs(&resolved.reference, &guest_init_version, error),
        };
        let reference = resolved.reference;
        let cache_key = format!(
            "{}-{}-{}",
            source_key(&reference),
            digest.trim_start_matches("sha256:"),
            guest_init_version
        );
        let image_path = Path::new(ROOTFS_CACHE_DIR).join(format!("{}.ext4", cache_key));

        if image_path.exists() {
            info!(image = %image, digest = %digest, path = ?image_path, "Rootfs cache hit");
            return Ok(image_path);
        }

        let lock = build_lock(&cache_key);
        let _guard = lock.lock().await;
        if image_path.exists() {
            info!(image = %image, digest = %digest, path = ?image_path, "Rootfs cache hit after wait");
            return Ok(image_path);
        }

        info!(image = %image, digest = %digest, "Building rootfs image");

        let (manifest, _) = self
            .client
            .pull_image_manifest(&reference, &auth)
            .await
            .context("Failed to pull image manifest")?;
        check_image_limits(&manifest)?;
        let mut config = Vec::new();
        self.download_blob(&reference, &manifest.config, &mut config)
            .await
            .context("Failed to pull image config")?;

        let extract_dir = Path::new(ROOTFS_CACHE_DIR).join(format!("{}.extract", cache_key));
        if extract_dir.exists() {
            debug!(path = ?extract_dir, stage = "extract_prepare", "Removing stale extraction directory");
            tokio::fs::remove_dir_all(&extract_dir)
                .await
                .context("Failed to clean up stale rootfs extraction directory")?;
        }
        tokio::fs::create_dir_all(&extract_dir)
            .await
            .context("Failed to create rootfs extraction directory")?;

        let build_result = self
            .build_extracted_rootfs(&reference, &manifest, &config, &extract_dir)
            .await;

        if build_result.is_err() {
            debug!(path = ?extract_dir, stage = "extract_cleanup", "Removing extraction directory after failure");
            tokio::fs::remove_dir_all(&extract_dir)
                .await
                .context("Failed to clean up rootfs extraction directory after failure")?;
        }
        let ownership = build_result?;

        let tmp_image_path = Path::new(ROOTFS_CACHE_DIR).join(format!("{}.ext4.tmp", cache_key));
        debug!(path = ?tmp_image_path, stage = "build_ext4", "Building ext4 image");
        build_ext4_image(&extract_dir, &tmp_image_path).await?;
        let rootfs_in_bundle = Path::new(CONTAINER_BUNDLE_DIR).join(CONTAINER_ROOTFS_DIR);
        ownership
            .apply_to_image(
                &extract_dir.join(&rootfs_in_bundle),
                &Path::new("/").join(&rootfs_in_bundle),
                &tmp_image_path,
            )
            .await?;

        tokio::fs::remove_dir_all(&extract_dir)
            .await
            .context("Failed to clean up rootfs extraction directory")?;

        tokio::fs::rename(&tmp_image_path, &image_path)
            .await
            .context("Failed to finalize rootfs image")?;

        info!(image = %image, path = ?image_path, "Rootfs image ready");

        Ok(image_path)
    }

    async fn download_blob(
        &self,
        reference: &Reference,
        blob: &OciDescriptor,
        target: &mut (impl AsyncWrite + Unpin),
    ) -> Result<()> {
        let mut stream = self
            .client
            .pull_blob_stream(reference, blob)
            .await
            .context("Failed to start blob download")?;
        let mut received = 0u64;
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.context("Failed to download image blob")?;
            received += chunk.len() as u64;
            anyhow::ensure!(
                received <= blob.size.max(0) as u64,
                "Blob exceeds its declared size digest={}",
                blob.digest
            );
            target
                .write_all(&chunk)
                .await
                .context("Failed to write image blob")?;
        }
        target.flush().await.context("Failed to flush image blob")
    }

    async fn download_layer(
        &self,
        reference: &Reference,
        layer: &OciDescriptor,
        path: &Path,
    ) -> Result<()> {
        let mut file = tokio::fs::File::create(path)
            .await
            .context("Failed to create layer download file")?;
        self.download_blob(reference, layer, &mut file).await
    }

    async fn build_extracted_rootfs(
        &self,
        reference: &Reference,
        manifest: &OciImageManifest,
        config: &[u8],
        extract_dir: &Path,
    ) -> Result<Ownership> {
        let bundle_dir = extract_dir.join(CONTAINER_BUNDLE_DIR);
        let rootfs_dir = bundle_dir.join(CONTAINER_ROOTFS_DIR);
        tokio::fs::create_dir_all(&rootfs_dir)
            .await
            .context("Failed to create container rootfs directory")?;

        let layer_path = extract_dir.with_extension("layer");
        let mut unpack_budget = MAX_UNPACKED_IMAGE_BYTES;
        let mut ownership = Ownership::default();
        for (index, layer) in manifest.layers.iter().enumerate() {
            debug!(
                stage = "extract_layer",
                layer_index = index,
                layer_size = layer.size,
                media_type = %layer.media_type,
                "Extracting image layer"
            );
            let result = match self.download_layer(reference, layer, &layer_path).await {
                Ok(()) => extract_layer(&layer_path, &rootfs_dir, unpack_budget, ownership).await,
                Err(error) => Err(error),
            };
            tokio::fs::remove_file(&layer_path).await.ok();
            let (unpacked, recorded) = result.context("Failed to extract image layer")?;
            unpack_budget -= unpacked;
            ownership = recorded;
        }

        debug!(
            stage = "write_runtime_config",
            "Writing OCI runtime config.json"
        );
        write_runtime_config(config, &bundle_dir).await?;

        debug!(stage = "install_guest_init", "Installing guest-init binary");
        install_guest_init(extract_dir).await?;

        debug!(
            stage = "create_root_dirs",
            "Creating standard guest root directories"
        );
        create_guest_root_dirs(extract_dir).await?;

        Ok(ownership)
    }
}

fn check_image_limits(manifest: &OciImageManifest) -> Result<()> {
    anyhow::ensure!(
        manifest.layers.len() <= MAX_LAYER_COUNT,
        "Image has too many layers count={}",
        manifest.layers.len()
    );
    anyhow::ensure!(
        manifest.config.size <= MAX_CONFIG_BYTES,
        "Image config is too large bytes={}",
        manifest.config.size
    );
    let mut total = 0u64;
    for layer in &manifest.layers {
        anyhow::ensure!(
            GZIP_LAYER_MEDIA_TYPES.contains(&layer.media_type.as_str()),
            "Unsupported layer media type {}",
            layer.media_type
        );
        anyhow::ensure!(layer.size >= 0, "Layer declares a negative size");
        total = total.saturating_add(layer.size as u64);
    }
    anyhow::ensure!(
        total <= MAX_COMPRESSED_IMAGE_BYTES,
        "Image exceeds the download limit bytes={total} limit={MAX_COMPRESSED_IMAGE_BYTES}"
    );
    Ok(())
}

#[cfg(test)]
mod tests;
