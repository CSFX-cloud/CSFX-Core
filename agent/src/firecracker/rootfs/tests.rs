use super::image::*;
use super::layers::*;
use super::ownership::Ownership;
use super::runtime_spec::*;
use super::*;
use oci_spec::runtime::Capability;
use std::convert::Infallible;
use std::io::Write;

#[test]
fn only_definitive_registry_answers_block_the_cache_fallback() {
    let missing = anyhow::anyhow!("OCI API errors: [OCI API error: manifest unknown]");
    let outage = anyhow::anyhow!("error sending request: connection refused");
    assert!(is_missing_image(&missing));
    assert!(!is_missing_image(&outage));
}

#[test]
fn docker_hub_images_are_routed_through_the_mirror() {
    let reference = resolve_reference("nginx:1.27", Some("localhost:5050"), None)
        .unwrap()
        .reference;
    assert_eq!(reference.registry(), "localhost:5050");
    assert_eq!(reference.repository(), "library/nginx");
    assert_eq!(reference.tag(), Some("1.27"));
}

#[test]
fn site_images_resolve_to_the_site_registry_even_with_a_mirror() {
    let site = SiteRegistry::from_gateway("https://10.0.0.5:8000", "key").unwrap();
    let image = "sites.csfx.invalid/abc:12345678";
    let resolved = resolve_reference(image, Some("localhost:5050"), Some(&site)).unwrap();
    assert_eq!(resolved.reference.whole(), "10.0.0.5:5060/abc:12345678");
    assert!(matches!(
        auth_for(resolved.use_site_credentials, Some(&site)),
        RegistryAuth::Basic(user, _) if user == "agent"
    ));
    assert!(resolve_reference(image, None, None).is_err());
}

#[test]
fn credentials_are_never_sent_to_other_registries() {
    let site = SiteRegistry::from_gateway("https://10.0.0.5:8000", "key").unwrap();
    let other = resolve_reference("ghcr.io/org/app:1", None, Some(&site)).unwrap();
    assert!(matches!(
        auth_for(other.use_site_credentials, Some(&site)),
        RegistryAuth::Anonymous
    ));
}

#[test]
fn group_repositories_on_the_site_registry_keep_their_credentials() {
    let site = SiteRegistry::from_gateway("https://10.0.0.5:8000", "key").unwrap();
    let resolved = resolve_reference("10.0.0.5:5060/rg-abc/main/app:1", None, Some(&site)).unwrap();
    assert!(resolved.use_site_credentials);
}

#[test]
fn site_repositories_cannot_be_referenced_directly() {
    let site = SiteRegistry::from_gateway("https://10.0.0.5:8000", "key").unwrap();
    for image in [
        "10.0.0.5:5060/00000000-0000-0000-0000-000000000000:1",
        "10.0.0.5:5060/abc@sha256:0000000000000000000000000000000000000000000000000000000000000000",
    ] {
        assert!(
            resolve_reference(image, None, Some(&site)).is_err(),
            "{image}"
        );
    }
}

#[test]
fn cache_keys_differ_per_registry_and_repository() {
    let first: Reference = "ghcr.io/org/app:1".parse().unwrap();
    let second: Reference = "ghcr.io/other/app:1".parse().unwrap();
    let third: Reference = "quay.io/org/app:1".parse().unwrap();
    assert_ne!(source_key(&first), source_key(&second));
    assert_ne!(source_key(&first), source_key(&third));
    assert_eq!(source_key(&first), source_key(&first));
}

#[test]
fn other_registries_bypass_the_mirror() {
    let image = "ghcr.io/csfx-cloud/csfx-site-builder:1";
    let reference = resolve_reference(image, Some("localhost:5050"), None)
        .unwrap()
        .reference;
    assert_eq!(reference.registry(), "ghcr.io");
    assert_eq!(reference.whole(), image);
}

fn layer_header(path: &str, entry_type: tar::EntryType, size: u64, mode: u32) -> tar::Header {
    let mut header = tar::Header::new_gnu();
    header.set_path(path).unwrap();
    header.set_entry_type(entry_type);
    header.set_size(size);
    header.set_mode(mode);
    header.set_uid(u64::from(unsafe { libc::geteuid() }));
    header.set_gid(u64::from(unsafe { libc::getegid() }));
    header.set_mtime(0);
    header.set_cksum();
    header
}

fn build_gzip_layer(entries: &[(&str, &[u8], bool)]) -> Vec<u8> {
    let mut builder = tar::Builder::new(Vec::new());
    for (path, contents, is_dir) in entries {
        if *is_dir {
            let header = layer_header(path, tar::EntryType::Directory, 0, 0o755);
            builder.append(&header, std::io::empty()).unwrap();
        } else {
            let header = layer_header(path, tar::EntryType::Regular, contents.len() as u64, 0o644);
            builder.append(&header, *contents).unwrap();
        }
    }
    let tar_bytes = builder.into_inner().unwrap();

    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    encoder.write_all(&tar_bytes).unwrap();
    encoder.finish().unwrap()
}

#[test]
fn whiteout_removes_earlier_layer_file() {
    let tmp = std::env::temp_dir().join(format!("csfx-rootfs-test-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(tmp.join("a")).unwrap();

    let layer1 = build_gzip_layer(&[("a/b.txt", b"hello", false)]);
    let layer2 = build_gzip_layer(&[("a/.wh.b.txt", b"", false)]);

    extract_layer_blocking(&layer1[..], &tmp, u64::MAX, &mut Ownership::default()).unwrap();
    assert!(tmp.join("a/b.txt").exists());

    extract_layer_blocking(&layer2[..], &tmp, u64::MAX, &mut Ownership::default()).unwrap();
    assert!(!tmp.join("a/b.txt").exists());

    std::fs::remove_dir_all(&tmp).unwrap();
}

#[test]
fn oci_users_resolve_numeric_ids() {
    assert_eq!(parse_oci_user(None).uid(), 0);
    assert_eq!(parse_oci_user(Some("1000")).uid(), 1000);
    assert_eq!(parse_oci_user(Some("1000")).gid(), 0);
    let both = parse_oci_user(Some("1000:2000"));
    assert_eq!((both.uid(), both.gid()), (1000, 2000));
    assert_eq!(parse_oci_user(Some("nginx")).uid(), 0);
}

#[test]
fn cache_key_components_are_sanitised() {
    assert_eq!(sanitize_cache_key_component("a/b:c.d"), "a-b-c-d");
    assert_eq!(sanitize_cache_key_component("abc123"), "abc123");
}

#[test]
fn runtime_spec_uses_entrypoint_cmd_and_defaults() {
    let config = oci_client::config::Config {
        entrypoint: Some(vec!["/entry".to_string()]),
        cmd: Some(vec!["--flag".to_string()]),
        user: Some("5:6".to_string()),
        working_dir: Some("/srv".to_string()),
        ..Default::default()
    };
    let spec = build_runtime_spec(&config).unwrap();
    let process = spec.process().as_ref().unwrap();
    assert_eq!(
        process.args().as_ref().unwrap(),
        &vec!["/entry".to_string(), "--flag".to_string()]
    );
    assert_eq!(process.cwd().to_str(), Some("/srv"));
    assert_eq!(process.user().uid(), 5);
    assert_eq!(process.rlimits().as_ref().unwrap()[0].hard(), 65536);
    assert!(process
        .env()
        .as_ref()
        .unwrap()
        .iter()
        .any(|entry| entry.starts_with("PATH=")));
    assert_eq!(spec.hostname().as_deref(), Some("csfx"));
}

#[test]
fn empty_image_config_falls_back_to_a_shell_in_root() {
    let config = oci_client::config::Config {
        env: Some(vec!["PATH=/custom".to_string()]),
        working_dir: Some(String::new()),
        ..Default::default()
    };
    let spec = build_runtime_spec(&config).unwrap();
    let process = spec.process().as_ref().unwrap();
    assert_eq!(process.args().as_ref().unwrap(), &vec!["sh".to_string()]);
    assert_eq!(process.cwd().to_str(), Some("/"));
    assert_eq!(
        process.env().as_ref().unwrap(),
        &vec!["PATH=/custom".to_string()]
    );
    assert!(default_container_capabilities().contains(&Capability::NetBindService));
}

#[test]
fn opaque_whiteouts_clear_the_directory() {
    let tmp = std::env::temp_dir().join(format!("csfx-rootfs-test-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(tmp.join("a/sub")).unwrap();
    std::fs::write(tmp.join("a/old.txt"), b"x").unwrap();

    let layer = build_gzip_layer(&[("a/.wh..wh..opq", b"", false), ("a/new.txt", b"y", false)]);
    extract_layer_blocking(&layer[..], &tmp, u64::MAX, &mut Ownership::default()).unwrap();

    assert!(!tmp.join("a/old.txt").exists());
    assert!(!tmp.join("a/sub").exists());
    assert!(tmp.join("a/new.txt").exists());
    std::fs::remove_dir_all(&tmp).unwrap();
}

#[test]
fn whiteouts_also_remove_directories() {
    let tmp = std::env::temp_dir().join(format!("csfx-rootfs-test-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(tmp.join("a/dir")).unwrap();
    apply_whiteout(&tmp, Path::new("a/.wh.dir"), "dir").unwrap();
    assert!(!tmp.join("a/dir").exists());
    clear_opaque_directory(&tmp, Path::new("missing/.wh..wh..opq")).unwrap();
    std::fs::remove_dir_all(&tmp).unwrap();
}

fn raw_whiteout_layer(path: &str) -> Vec<u8> {
    let mut header = layer_header("placeholder", tar::EntryType::Regular, 0, 0o644);
    let name = &mut header.as_old_mut().name;
    name.fill(0);
    name[..path.len()].copy_from_slice(path.as_bytes());
    header.set_cksum();
    let mut builder = tar::Builder::new(Vec::new());
    builder.append(&header, std::io::empty()).unwrap();
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    encoder.write_all(&builder.into_inner().unwrap()).unwrap();
    encoder.finish().unwrap()
}

fn symlink_layer(path: &str, target: &str) -> Vec<u8> {
    let mut header = layer_header(path, tar::EntryType::Symlink, 0, 0o777);
    header.set_link_name(target).unwrap();
    header.set_cksum();
    let mut builder = tar::Builder::new(Vec::new());
    builder.append(&header, std::io::empty()).unwrap();
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    encoder.write_all(&builder.into_inner().unwrap()).unwrap();
    encoder.finish().unwrap()
}

fn sandbox() -> (PathBuf, PathBuf) {
    let root = PathBuf::from(format!(
        "/tmp/csfx-rootfs-{}",
        uuid::Uuid::new_v4().simple()
    ));
    let dest = root.join("dest");
    let outside = root.join("outside");
    std::fs::create_dir_all(&dest).unwrap();
    std::fs::create_dir_all(outside.join("sub")).unwrap();
    std::fs::write(outside.join("keep.txt"), b"x").unwrap();
    std::fs::write(outside.join("sub/keep.txt"), b"x").unwrap();
    (root, outside)
}

fn assert_outside_untouched(outside: &Path) {
    assert!(outside.join("keep.txt").exists());
    assert!(outside.join("sub/keep.txt").exists());
}

#[test]
fn whiteouts_with_parent_traversal_are_refused() {
    let (root, outside) = sandbox();
    let dest = root.join("dest");
    for path in [
        "../outside/.wh.keep.txt",
        "../outside/.wh..wh..opq",
        "a/../../outside/.wh.sub",
    ] {
        let layer = raw_whiteout_layer(path);
        assert!(
            extract_layer_blocking(&layer[..], &dest, u64::MAX, &mut Ownership::default()).is_err(),
            "{path}"
        );
    }
    assert_outside_untouched(&outside);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn absolute_entries_only_touch_the_unpacked_image() {
    use std::os::unix::fs::PermissionsExt;
    let (dest, outside) = sandbox();
    let target = outside.join("keep.txt");
    std::fs::write(&target, b"host").unwrap();
    std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o400)).unwrap();

    let mut header = layer_header("placeholder", tar::EntryType::Regular, 0, 0o644);
    let name = target.to_str().unwrap().as_bytes();
    header.as_mut_bytes()[..100].fill(0);
    header.as_mut_bytes()[..name.len()].copy_from_slice(name);
    header.set_cksum();
    let mut builder = tar::Builder::new(flate2::write::GzEncoder::new(
        Vec::new(),
        flate2::Compression::fast(),
    ));
    builder.append(&header, std::io::empty()).unwrap();
    let layer = builder.into_inner().unwrap().finish().unwrap();
    extract_layer_blocking(&layer[..], &dest, u64::MAX, &mut Ownership::default()).unwrap();

    let mode = std::fs::metadata(&target).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o400);
    assert!(dest.join(target.strip_prefix("/").unwrap()).exists());
}

#[test]
fn whiteouts_with_absolute_paths_are_refused() {
    let (root, outside) = sandbox();
    let dest = root.join("dest");
    let absolute = outside.join(".wh.keep.txt");
    let layer = raw_whiteout_layer(absolute.to_str().unwrap());
    assert!(
        extract_layer_blocking(&layer[..], &dest, u64::MAX, &mut Ownership::default()).is_err()
    );
    let opaque = outside.join(".wh..wh..opq");
    let layer = raw_whiteout_layer(opaque.to_str().unwrap());
    assert!(
        extract_layer_blocking(&layer[..], &dest, u64::MAX, &mut Ownership::default()).is_err()
    );
    assert_outside_untouched(&outside);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn whiteouts_through_symlinks_are_refused() {
    let (root, outside) = sandbox();
    let dest = root.join("dest");
    let link = symlink_layer("a", outside.to_str().unwrap());
    extract_layer_blocking(&link[..], &dest, u64::MAX, &mut Ownership::default()).unwrap();

    for path in ["a/.wh.keep.txt", "a/sub/.wh.keep.txt", "a/sub/.wh..wh..opq"] {
        let layer = build_gzip_layer(&[(path, b"", false)]);
        assert!(
            extract_layer_blocking(&layer[..], &dest, u64::MAX, &mut Ownership::default()).is_err(),
            "{path}"
        );
    }
    assert_outside_untouched(&outside);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn whiteouts_remove_symlinks_without_following_them() {
    let (root, outside) = sandbox();
    let dest = root.join("dest");
    let link = symlink_layer("link", outside.to_str().unwrap());
    extract_layer_blocking(&link[..], &dest, u64::MAX, &mut Ownership::default()).unwrap();

    let layer = build_gzip_layer(&[(".wh.link", b"", false)]);
    extract_layer_blocking(&layer[..], &dest, u64::MAX, &mut Ownership::default()).unwrap();

    assert!(std::fs::symlink_metadata(dest.join("link")).is_err());
    assert_outside_untouched(&outside);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn whiteout_names_cannot_target_their_own_directory() {
    let (root, _) = sandbox();
    let dest = root.join("dest");
    std::fs::create_dir_all(dest.join("a")).unwrap();
    for name in ["", ".", "..", "x/y"] {
        assert!(apply_whiteout(&dest, Path::new("a/.wh.x"), name).is_err());
    }
    assert!(dest.join("a").exists());
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn unsafe_layer_entries_are_refused() {
    let tmp = std::env::temp_dir().join(format!("csfx-rootfs-test-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&tmp).unwrap();
    assert!(
        extract_layer_blocking(&b"not gzip"[..], &tmp, u64::MAX, &mut Ownership::default())
            .is_err()
    );
    std::fs::remove_dir_all(&tmp).unwrap();
}

#[tokio::test]
async fn layers_extract_asynchronously_and_config_is_written() {
    let tmp = std::env::temp_dir().join(format!("csfx-rootfs-test-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&tmp).unwrap();
    let layer = build_gzip_layer(&[("d", b"", true), ("d/f", b"z", false)]);
    let layer_path = tmp.join("layer.tar.gz");
    std::fs::write(&layer_path, &layer).unwrap();
    let (unpacked, _) = extract_layer(&layer_path, &tmp, u64::MAX, Ownership::default())
        .await
        .unwrap();
    assert!(unpacked > 0);
    assert_eq!(std::fs::read(tmp.join("d/f")).unwrap(), b"z");

    let config = br#"{"architecture":"amd64","os":"linux","rootfs":{"type":"layers","diff_ids":[]},"config":{"Cmd":["run"]}}"#;
    write_runtime_config(config, &tmp).await.unwrap();
    assert!(tmp.join("config.json").exists());
    assert!(write_runtime_config(b"{", &tmp).await.is_err());
    std::fs::remove_dir_all(&tmp).unwrap();
}

#[test]
fn layers_exceeding_the_unpack_budget_are_refused() {
    let layer = build_gzip_layer(&[("big", &[0u8; 64 * 1024], false)]);
    let (_, dest) = sandbox();
    assert!(extract_layer_blocking(&layer[..], &dest, 1024, &mut Ownership::default()).is_err());
    assert!(extract_layer_blocking(&layer[..], &dest, u64::MAX, &mut Ownership::default()).is_ok());
}

fn manifest_with_layers(sizes: &[i64], media_type: &str) -> OciImageManifest {
    OciImageManifest {
        layers: sizes
            .iter()
            .map(|size| OciDescriptor {
                media_type: media_type.to_string(),
                size: *size,
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    }
}

#[test]
fn image_limits_bound_layers_downloads_and_config() {
    let gzip = GZIP_LAYER_MEDIA_TYPES[0];
    let ok = manifest_with_layers(&[1024, 2048], gzip);
    assert!(check_image_limits(&ok).is_ok());
    let mut large_config = ok.clone();
    large_config.config.size = MAX_CONFIG_BYTES + 1;
    assert!(check_image_limits(&large_config).is_err());
    let huge = manifest_with_layers(&[MAX_COMPRESSED_IMAGE_BYTES as i64, 1], gzip);
    assert!(check_image_limits(&huge).is_err());
    let many = manifest_with_layers(&vec![1; MAX_LAYER_COUNT + 1], gzip);
    assert!(check_image_limits(&many).is_err());
    assert!(check_image_limits(&manifest_with_layers(&[-1], gzip)).is_err());
    let foreign = manifest_with_layers(&[1], "application/zip");
    assert!(check_image_limits(&foreign).is_err());
}

#[test]
fn digests_are_cached_per_reference() {
    assert!(cached_digest("ref-never-stored").is_none());
    store_digest("ref-stored", "sha256:abc");
    assert_eq!(cached_digest("ref-stored").as_deref(), Some("sha256:abc"));
    assert!(Arc::ptr_eq(&build_lock("k"), &build_lock("k")));
    assert!(!Arc::ptr_eq(&build_lock("k"), &build_lock("other")));
}

fn cache_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("csfx-rootfs-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn the_newest_matching_rootfs_is_used_without_a_registry() {
    let dir = cache_dir();
    std::fs::write(dir.join("aaaa-old-v1.ext4"), b"").unwrap();
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(dir.join("aaaa-new-v1.ext4"), b"").unwrap();
    std::fs::write(dir.join("bbbb-other-v1.ext4"), b"").unwrap();
    std::fs::write(dir.join("aaaa-new-v2.ext4"), b"").unwrap();
    std::fs::write(dir.join("aaaa-new-v1.extract"), b"").unwrap();

    let found = latest_cached(&dir, "aaaa", "v1").unwrap();

    assert!(found.ends_with("aaaa-new-v1.ext4"));
}

#[test]
fn nothing_is_found_for_unknown_images() {
    assert!(latest_cached(&cache_dir(), "aaaa", "v1").is_none());
    assert!(latest_cached(Path::new("/nonexistent-csfx"), "aaaa", "v1").is_none());
}

#[test]
fn an_unresolvable_image_without_a_cache_keeps_the_original_error() {
    let reference: Reference = "registry.invalid/never-built:1".parse().unwrap();

    let error = cached_rootfs(&reference, "v-none", anyhow::anyhow!("registry down")).unwrap_err();

    assert_eq!(error.to_string(), "registry down");
}

async fn endless_registry() -> String {
    let blob = || async {
        let chunk = axum::body::Bytes::from_static(&[b'a'; 4096]);
        let chunks = futures_util::stream::repeat_with(move || Ok::<_, Infallible>(chunk.clone()));
        axum::body::Body::from_stream(chunks)
    };
    let router = axum::Router::new()
        .route("/v2/", axum::routing::get(|| async {}))
        .route("/v2/app/blobs/{digest}", axum::routing::get(blob));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    tokio::spawn(async move { axum::serve(listener, router).await });
    address
}

#[tokio::test]
async fn blobs_larger_than_declared_are_refused_while_downloading() {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let registry = endless_registry().await;
    let builder = RootfsBuilder {
        client: Client::new(ClientConfig {
            protocol: ClientProtocol::Http,
            ..Default::default()
        }),
        registry_mirror: None,
        site_registry: None,
    };
    let reference: Reference = format!("{registry}/app:1").parse().unwrap();
    let config = OciDescriptor {
        digest: format!("sha256:{}", "0".repeat(64)),
        size: MAX_CONFIG_BYTES,
        ..Default::default()
    };
    let mut received = Vec::new();
    let error = builder
        .download_blob(&reference, &config, &mut received)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("declared size"), "{error:#}");
    assert!(received.len() as i64 <= MAX_CONFIG_BYTES);
}
