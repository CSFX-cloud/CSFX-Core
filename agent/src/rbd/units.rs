use anyhow::{bail, ensure, Context, Result};
use std::path::Path;

use super::{is_volume_device, list_rbd_mapped, local, map_image, unmap_image_device, MappedImage};
use crate::cmd;

pub(super) const MAP_UNIT_PREFIX: &str = "csfx-rbd-map@";
const UNMAP_UNIT_PREFIX: &str = "csfx-rbd-unmap@";
const GROW_UNIT_PREFIX: &str = "csfx-fsgrow@";
const E2FSCK_MAX_CORRECTED_EXIT_CODE: i32 = 1;
const UDEV_SETTLE_TIMEOUT: &str = "--timeout=30";

pub async fn map_device(pool: &str, image: &str, size_gb: u64, node_local: bool) -> Result<String> {
    if node_local {
        parse_image_spec(&format!("{pool}/{image}"))?;
        local::ensure_image_size(&local::required_dir()?, pool, image, size_gb).await?;
    }
    start_image_unit(MAP_UNIT_PREFIX, pool, image).await?;
    mapped_device_of(pool, image, node_local)
        .await?
        .with_context(|| format!("rbd image {pool}/{image} is not mapped after its map unit ran"))
}

pub async fn unmap_device(device: &str) -> Result<()> {
    let Some(mapped) = mapped_images(local::is_loop_device(device))
        .await?
        .into_iter()
        .find(|mapped| mapped.device == device)
    else {
        return Ok(());
    };
    start_image_unit(UNMAP_UNIT_PREFIX, &mapped.pool, &mapped.image).await
}

pub async fn run_in_unit(action: Option<String>, spec: Option<String>) -> Result<()> {
    let spec = spec.context("missing rbd image")?;
    let (pool, image) = parse_image_spec(&spec)?;
    match action.as_deref() {
        Some("map") => {
            if local::holds_image(pool, image) {
                local::attach(&local::required_dir()?, pool, image).await?;
            } else {
                map_image(pool, image).await?;
            }
            cmd::run_ok("udevadm", &["settle", UDEV_SETTLE_TIMEOUT], &[]).await
        }
        Some("unmap") => {
            let node_local = local::holds_image(pool, image);
            match mapped_device_of(pool, image, node_local).await? {
                Some(device) if node_local => local::detach(&device).await,
                Some(device) => unmap_image_device(&device).await,
                None => Ok(()),
            }
        }
        _ => bail!("unknown rbd unit action"),
    }
}

pub(super) async fn start_image_unit(prefix: &str, pool: &str, image: &str) -> Result<()> {
    let spec = format!("{pool}/{image}");
    parse_image_spec(&spec)?;
    let unit = format!("{prefix}{}", escape_instance(&spec));
    cmd::run_ok("systemctl", &["start", &unit], &[])
        .await
        .with_context(|| format!("Failed to run {unit}"))
}

async fn mapped_images(node_local: bool) -> Result<Vec<MappedImage>> {
    if node_local {
        return local::list_attached(&local::required_dir()?).await;
    }
    list_rbd_mapped().await
}

async fn mapped_device_of(pool: &str, image: &str, node_local: bool) -> Result<Option<String>> {
    Ok(mapped_images(node_local)
        .await?
        .into_iter()
        .find(|mapped| mapped.pool == pool && mapped.image == image)
        .map(|mapped| mapped.device))
}

fn parse_image_spec(spec: &str) -> Result<(&str, &str)> {
    let (pool, image) = spec
        .rsplit_once('/')
        .with_context(|| format!("invalid rbd image {spec}"))?;
    ensure!(
        pool.splitn(2, '/').all(is_image_name) && is_image_name(image),
        "invalid rbd image {spec}"
    );
    Ok((pool, image))
}

fn is_image_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

fn escape_instance(value: &str) -> String {
    value
        .bytes()
        .map(|byte| match byte {
            b'/' => "-".to_string(),
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'_' | b'.' | b':' => {
                (byte as char).to_string()
            }
            _ => format!("\\x{byte:02x}"),
        })
        .collect()
}

pub async fn grow_filesystem(device: &str) -> Result<()> {
    let resolved = tokio::fs::canonicalize(device)
        .await
        .with_context(|| format!("Failed to resolve volume device {device}"))?;
    ensure!(
        is_volume_device(&resolved),
        "{resolved:?} is not a volume block device"
    );
    let name = resolved
        .file_name()
        .context("volume device has no name")?
        .to_string_lossy();
    crate::cmd::run_ok(
        "systemctl",
        &["start", &format!("{GROW_UNIT_PREFIX}{name}")],
        &[],
    )
    .await
    .with_context(|| format!("filesystem grow failed device={device}"))
}

pub fn grow_filesystem_in_unit(device_name: Option<String>) -> Result<()> {
    let device = Path::new("/dev").join(device_name.context("missing volume device name")?);
    ensure!(
        is_volume_device(&device),
        "{device:?} is not a volume block device"
    );

    let check = std::process::Command::new("e2fsck")
        .arg("-fp")
        .arg(&device)
        .status()
        .context("Failed to execute e2fsck")?;
    ensure!(
        check
            .code()
            .is_some_and(|code| code <= E2FSCK_MAX_CORRECTED_EXIT_CODE),
        "e2fsck failed device={device:?} status={check}"
    );

    let resize = std::process::Command::new("resize2fs")
        .arg(&device)
        .status()
        .context("Failed to execute resize2fs")?;
    ensure!(
        resize.success(),
        "resize2fs failed device={device:?} status={resize}"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::FakeTools;

    const SHOWMAPPED: &str = r#"echo '[{"pool":"csfx","name":"vol-1","device":"/dev/rbd3"}]'"#;

    #[test]
    fn image_specs_only_allow_plain_pool_and_image_names() {
        assert_eq!(parse_image_spec("csfx/vol-1").unwrap(), ("csfx", "vol-1"));
        assert_eq!(
            parse_image_spec("csfx/csfx/vol-1").unwrap(),
            ("csfx/csfx", "vol-1")
        );
        for invalid in [
            "csfx", "csfx/-o", "-m/x", "a/b/c/d", "a/-n/c", "a/b c", "/x",
        ] {
            assert!(parse_image_spec(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn instances_are_escaped_like_systemd_escape() {
        assert_eq!(
            escape_instance("csfx-volumes/csfx-vol-a_b.1"),
            "csfx\\x2dvolumes-csfx\\x2dvol\\x2da_b.1"
        );
    }

    #[tokio::test]
    async fn mapping_runs_the_map_unit_and_returns_the_mapped_device() {
        let tools = FakeTools::install(&[("systemctl", "exit 0"), ("rbd", SHOWMAPPED)]);

        assert_eq!(
            map_device("csfx", "vol-1", 5, false).await.unwrap(),
            "/dev/rbd3"
        );

        assert_eq!(
            tools.calls("systemctl"),
            vec!["start csfx-rbd-map@csfx-vol\\x2d1".to_string()]
        );
    }

    #[tokio::test]
    async fn mapping_fails_when_the_image_did_not_show_up() {
        let _tools = FakeTools::install(&[("systemctl", "exit 0"), ("rbd", "echo '[]'")]);
        let error = map_device("csfx", "vol-1", 5, false)
            .await
            .unwrap_err()
            .to_string();
        assert!(error.contains("is not mapped"));
        assert!(map_device("csfx", "-o", 5, false).await.is_err());
    }

    #[tokio::test]
    async fn unmapping_resolves_the_image_and_skips_unknown_devices() {
        let tools = FakeTools::install(&[("systemctl", "exit 0"), ("rbd", SHOWMAPPED)]);

        unmap_device("/dev/rbd3").await.unwrap();
        unmap_device("/dev/rbd9").await.unwrap();

        assert_eq!(
            tools.calls("systemctl"),
            vec!["start csfx-rbd-unmap@csfx-vol\\x2d1".to_string()]
        );
    }

    #[tokio::test]
    async fn the_unit_side_maps_settles_and_unmaps_by_image() {
        let tools = FakeTools::install(&[
            (
                "rbd",
                r#"case "$1" in map) echo /dev/rbd3;; showmapped) echo '[{"pool":"csfx","name":"vol-1","device":"/dev/rbd3"}]';; esac"#,
            ),
            ("udevadm", "exit 0"),
        ]);

        run_in_unit(Some("map".to_string()), Some("csfx/vol-1".to_string()))
            .await
            .unwrap();
        run_in_unit(Some("unmap".to_string()), Some("csfx/vol-1".to_string()))
            .await
            .unwrap();

        assert!(tools.calls("rbd")[0].starts_with("map csfx/vol-1 "));
        assert!(tools
            .calls("rbd")
            .iter()
            .any(|call| call.starts_with("unmap /dev/rbd3 ")));
        assert_eq!(
            tools.calls("udevadm"),
            vec!["settle --timeout=30".to_string()]
        );
        assert!(
            run_in_unit(Some("wipe".to_string()), Some("csfx/vol-1".to_string()))
                .await
                .is_err()
        );
        assert!(
            run_in_unit(Some("map".to_string()), Some("csfx/-o".to_string()))
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn growing_starts_the_template_unit_of_the_resolved_device() {
        let tools = FakeTools::install(&[("systemctl", "exit 0")]);
        let error = grow_filesystem("/etc/passwd")
            .await
            .unwrap_err()
            .to_string();
        assert!(error.contains("is not a volume block device"));
        assert!(grow_filesystem("/nonexistent/rbd0").await.is_err());
        assert!(tools.calls("systemctl").is_empty());
    }

    #[test]
    fn the_unit_side_refuses_devices_outside_the_volume_set() {
        for name in [
            None,
            Some("sda".to_string()),
            Some("../etc/passwd".to_string()),
        ] {
            assert!(grow_filesystem_in_unit(name).is_err());
        }
    }

    #[test]
    fn the_unit_side_checks_then_resizes_and_stops_on_uncorrectable_errors() {
        {
            let tools = FakeTools::install(&[("e2fsck", "exit 1"), ("resize2fs", "exit 0")]);
            grow_filesystem_in_unit(Some("rbd0".to_string())).unwrap();
            assert_eq!(tools.calls("e2fsck"), vec!["-fp /dev/rbd0".to_string()]);
            assert_eq!(tools.calls("resize2fs"), vec!["/dev/rbd0".to_string()]);
        }
        let tools = FakeTools::install(&[("e2fsck", "exit 4"), ("resize2fs", "exit 0")]);
        assert!(grow_filesystem_in_unit(Some("rbd0".to_string())).is_err());
        assert!(tools.calls("resize2fs").is_empty());
    }

    #[tokio::test]
    async fn the_unit_side_attaches_local_images_and_maps_everything_else_with_rbd() {
        let dir = std::env::temp_dir().join(format!("csfx-units-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("csfx")).unwrap();
        std::fs::write(dir.join("csfx").join("local-1.img"), b"").unwrap();
        let tools = FakeTools::install(&[
            (
                "losetup",
                r#"case "$1" in --list) echo '{"loopdevices":[]}';; *) echo /dev/loop2;; esac"#,
            ),
            ("rbd", "echo /dev/rbd3"),
            ("udevadm", "exit 0"),
        ]);
        std::env::set_var("CSFX_LOCAL_VOLUME_DIR", &dir);

        let local = run_in_unit(Some("map".to_string()), Some("csfx/local-1".to_string())).await;
        let shared = run_in_unit(Some("map".to_string()), Some("csfx/shared-1".to_string())).await;
        std::env::remove_var("CSFX_LOCAL_VOLUME_DIR");
        let missing_dir = map_device("csfx", "local-2", 1, true).await;

        local.unwrap();
        shared.unwrap();
        assert!(tools
            .calls("losetup")
            .iter()
            .any(|call| call.starts_with("--find --show ")));
        assert!(tools.calls("rbd")[0].starts_with("map csfx/shared-1 "));
        assert!(missing_dir
            .unwrap_err()
            .to_string()
            .contains("local volumes are not configured"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
