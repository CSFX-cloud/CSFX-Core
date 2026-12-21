use super::*;
#[test]
fn parses_array_output() {
    let raw = br#"[{"id":"0","pool":"csfx","namespace":"","name":"vol-1","snap":"-","device":"/dev/rbd0"}]"#;
    let mapped = parse_showmapped(raw).unwrap();
    assert_eq!(mapped.len(), 1);
    assert_eq!(mapped[0].pool, "csfx");
    assert_eq!(mapped[0].image, "vol-1");
    assert_eq!(mapped[0].device, "/dev/rbd0");
}

#[test]
fn parses_legacy_object_output() {
    let raw = br#"{"0":{"pool":"csfx","name":"vol-1","snap":"-","device":"/dev/rbd0"}}"#;
    let mapped = parse_showmapped(raw).unwrap();
    assert_eq!(mapped[0].device, "/dev/rbd0");
}

#[test]
fn rejects_invalid_output() {
    assert!(parse_showmapped(b"not json").is_err());
    assert!(parse_showmapped(b"42").is_err());
}

use crate::testing::FakeTools;

#[tokio::test]
async fn mapping_returns_the_trimmed_device_and_passes_ceph_arguments() {
    let tools = FakeTools::install(&[("rbd", "echo '\"/dev/rbd3\"'")]);

    let device = map_image("csfx", "vol-1").await.unwrap();

    assert_eq!(device, "/dev/rbd3");
    let call = &tools.calls("rbd")[0];
    assert!(call.starts_with("map csfx/vol-1 -o exclusive,lock_timeout=30 "));
    assert!(call.contains("--name client."));
}

#[test]
fn monitors_are_passed_only_when_configured_statically() {
    let args = |mon_hosts: Option<&str>| {
        let mut command = Command::new("rbd");
        CephClientArgs {
            mon_hosts: mon_hosts.map(str::to_string),
            keyring_path: None,
            client_name: "csfx".to_string(),
        }
        .apply(&mut command);
        command
            .as_std()
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        args(Some("mon1:6789")),
        ["-m", "mon1:6789", "--name", "client.csfx"]
    );
    assert_eq!(args(None), ["--name", "client.csfx"]);
}

#[tokio::test]
async fn failed_mapping_reports_the_error_output() {
    let _tools = FakeTools::install(&[("rbd", "echo 'no such image' >&2\nexit 1")]);

    let error = map_image("csfx", "vol-1").await.unwrap_err().to_string();

    assert!(error.contains("rbd map failed"));
    assert!(error.contains("no such image"));
}

#[tokio::test]
async fn unmapping_passes_the_device_and_surfaces_failures() {
    {
        let tools = FakeTools::install(&[("rbd", "exit 0")]);
        unmap_image_device("/dev/rbd3").await.unwrap();
        assert!(tools.calls("rbd")[0].starts_with("unmap /dev/rbd3 "));
    }
    let _tools = FakeTools::install(&[("rbd", "echo busy >&2\nexit 16")]);
    let error = unmap_image_device("/dev/rbd3")
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("rbd unmap failed"));
}

#[tokio::test]
async fn mapped_images_are_listed_from_showmapped() {
    {
        let tools = FakeTools::install(&[(
            "rbd",
            r#"echo '[{"pool":"csfx","name":"vol-1","device":"/dev/rbd0"}]'"#,
        )]);
        let mapped = list_rbd_mapped().await.unwrap();
        assert_eq!(mapped.len(), 1);
        assert_eq!(
            tools.calls("rbd"),
            vec!["showmapped --format json".to_string()]
        );
    }
    let _tools = FakeTools::install(&[("rbd", "echo down >&2\nexit 1")]);
    assert!(list_rbd_mapped()
        .await
        .err()
        .unwrap()
        .to_string()
        .contains("rbd showmapped failed"));
}

#[tokio::test]
async fn formatted_devices_are_left_alone() {
    let tools = FakeTools::install(&[("blkid", "exit 0"), ("mkfs.ext4", "exit 0")]);

    ensure_filesystem("/dev/rbd0", "data").await.unwrap();

    assert_eq!(tools.calls("blkid"), vec!["-p /dev/rbd0".to_string()]);
    assert!(tools.calls("mkfs.ext4").is_empty());
}

#[tokio::test]
async fn images_smaller_than_requested_are_resized() {
    let tools = FakeTools::install(&[("blockdev", "echo 5368709120"), ("rbd", "exit 0")]);

    assert!(grow_image_to("csfx", "vol-1", "/dev/loop0", 10, false)
        .await
        .unwrap());
    assert!(tools.calls("rbd")[0].starts_with("resize csfx/vol-1 --size 10240"));
}

#[tokio::test]
async fn images_at_the_requested_size_are_left_alone() {
    let tools = FakeTools::install(&[("blockdev", "echo 10737418240"), ("rbd", "exit 0")]);

    assert!(!grow_image_to("csfx", "vol-1", "/dev/loop0", 10, false)
        .await
        .unwrap());
    assert!(tools.calls("rbd").is_empty());
}

#[test]
fn only_numbered_rbd_and_loop_devices_are_volume_devices() {
    assert!(is_volume_device(Path::new("/dev/rbd0")));
    assert!(is_volume_device(Path::new("/dev/loop12")));
    assert!(!is_volume_device(Path::new("/dev/sda")));
    assert!(!is_volume_device(Path::new("/dev/rbd")));
    assert!(!is_volume_device(Path::new("/dev/loop-control")));
    assert!(!is_volume_device(Path::new("/dev/rbd0p1x")));
}

#[tokio::test]
async fn empty_devices_are_formatted_with_a_label() {
    let tools = FakeTools::install(&[("blkid", "exit 2"), ("mkfs.ext4", "exit 0")]);

    ensure_filesystem("/dev/rbd0", "data").await.unwrap();

    assert_eq!(
        tools.calls("mkfs.ext4"),
        vec!["-q -L data /dev/rbd0".to_string()]
    );
}

#[tokio::test]
async fn probe_and_format_failures_are_reported() {
    {
        let _tools =
            FakeTools::install(&[("blkid", "echo io >&2\nexit 4"), ("mkfs.ext4", "exit 0")]);
        let error = ensure_filesystem("/dev/rbd0", "data")
            .await
            .unwrap_err()
            .to_string();
        assert!(error.contains("blkid probe failed"));
    }
    let _tools = FakeTools::install(&[("blkid", "exit 2"), ("mkfs.ext4", "echo full >&2\nexit 1")]);
    let error = ensure_filesystem("/dev/rbd0", "data")
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("mkfs.ext4 failed"));
}

#[test]
fn namespaced_mappings_match_the_volume_pool() {
    let raw = br#"[{"pool":"csfx","namespace":"csfx","name":"v","device":"/dev/rbd1"}]"#;
    assert_eq!(parse_showmapped(raw).unwrap()[0].pool, "csfx/csfx");
}

#[test]
fn node_keyrings_name_their_client() {
    let key = NodeKey {
        client_name: "csfx-node-ab".to_string(),
        key: "QUJD".to_string(),
    };
    let keyring = render_keyring(&key);
    assert_eq!(
        keyring_client_name(&keyring).as_deref(),
        Some("csfx-node-ab")
    );
}
