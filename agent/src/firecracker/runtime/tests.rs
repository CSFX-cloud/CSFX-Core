use super::boot::{create_metrics_fifo, guest_device_letter, reflink_copy, stage_rootfs_into_jail};
use super::lifecycle::apply_port_dnat;
use super::vsock::{
    query_volume_usage, request_guest_shutdown, vsock_uds_path, GUEST_USAGE_MAX_BYTES,
};
use super::*;
use crate::cgroup_stats::read_cgroup_u64;
use crate::runtime::Runtime;
use crate::vmm_unit::LaunchManifest;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[tokio::test]
async fn sidecar_metadata_round_trips() {
    let dir = std::env::temp_dir().join(format!("csfx-sidecar-test-{}", uuid::Uuid::new_v4()));
    tokio::fs::create_dir_all(&dir).await.unwrap();

    let metadata = VmSidecarMetadata {
        workload_id: "workload-1".to_string(),
        vsock_cid: 1234,
        tap_device: "fctap1234".to_string(),
        jailer_uid: 60001,
        resource_group_id: Some("rg-1".to_string()),
        guest_ip: Some("10.0.0.3".to_string()),
    };

    vm_host::write_sidecar(&dir, &metadata).await.unwrap();
    let read_back = vm_host::read_sidecar::<VmSidecarMetadata>(&dir)
        .await
        .unwrap();

    assert_eq!(read_back.workload_id, metadata.workload_id);
    assert_eq!(read_back.vsock_cid, metadata.vsock_cid);
    assert_eq!(read_back.tap_device, metadata.tap_device);
    assert_eq!(read_back.jailer_uid, metadata.jailer_uid);
    assert_eq!(read_back.resource_group_id, metadata.resource_group_id);
    assert_eq!(read_back.guest_ip, metadata.guest_ip);

    tokio::fs::remove_dir_all(&dir).await.unwrap();
}

#[tokio::test]
async fn missing_sidecar_metadata_returns_none() {
    let dir = std::env::temp_dir().join(format!("csfx-sidecar-test-{}", uuid::Uuid::new_v4()));
    assert!(vm_host::read_sidecar::<VmSidecarMetadata>(&dir)
        .await
        .is_none());
}

fn temp_dir() -> PathBuf {
    let id = uuid::Uuid::new_v4().simple().to_string();
    let dir = std::env::temp_dir().join(format!("fc-{}", &id[..8]));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn runtime() -> FirecrackerRuntime {
    crate::client::install_test_crypto_provider();
    let _tools = FakeTools::install(&[("ip", "exit 0")]);
    FirecrackerRuntime::new(
        "key".to_string(),
        Arc::new(crate::local_state::LocalState::open(
            std::env::temp_dir().join(format!("csfx-ls-{}.json", uuid::Uuid::new_v4())),
        )),
        Arc::new(crate::rg_dns::RgDnsRegistry::new()),
        None,
    )
}

fn handle(workload_id: &str, cid: u32, dir: &Path) -> VmHandle {
    VmHandle {
        workload_id: workload_id.to_string(),
        jailer_pid: std::process::id(),
        chroot_dir: dir.to_path_buf(),
        tap_device: "fctap1".to_string(),
        vsock_cid: cid,
        resource_group_id: None,
        cgroup_path: dir.join("cgroup"),
        metrics_path: dir.join("metrics.fifo"),
        previous_cpu_sample: Arc::default(),
    }
}

#[test]
fn identifiers_are_derived_from_the_workload_id() {
    let workload_id = "12345678-1234-5678-9abc-def012345678";
    assert_eq!(
        jailer_id_for(workload_id),
        "12345678123456789abcdef012345678"
    );
    assert_eq!(jailer_id_for(workload_id).len(), 32);
    assert_eq!(legacy_jailer_id(workload_id), "12345678");
    assert_eq!(
        jailer_unit_name("12345678"),
        "csfx-vmm-firecracker@12345678"
    );
    assert_eq!(guest_device_letter(0), "/dev/vdb");
    assert_eq!(guest_device_letter(2), "/dev/vdd");
    let path = cgroup_path_for(&jailer_id_for(workload_id));
    assert!(path.ends_with(format!(
        "system.slice/csfx-vmm-firecracker@{}.service",
        jailer_id_for(workload_id)
    )));
}

#[test]
fn workloads_sharing_a_prefix_get_distinct_jails() {
    let first = "12345678-aaaa-aaaa-aaaa-aaaaaaaaaaaa";
    let second = "12345678-bbbb-bbbb-bbbb-bbbbbbbbbbbb";
    assert_eq!(legacy_jailer_id(first), legacy_jailer_id(second));
    assert_ne!(jailer_id_for(first), jailer_id_for(second));
}

#[test]
fn chroot_dirs_are_found_by_the_full_id_and_by_the_legacy_short_id() {
    let workload_id = "12345678-1234-5678-9abc-def012345678";
    assert!(chroot_dir_for(workload_id).ends_with(jailer_id_for(workload_id)));
    assert_eq!(
        jailer_id_in(Path::new("/var/lib/csfx-agent/firecracker/abc")),
        "abc"
    );
}

#[test]
fn vsock_path_lives_inside_the_jail_root() {
    let chroot = Path::new("/c");
    let path = vsock_uds_path(Path::new("/c/12345678"));
    assert!(path.starts_with("/c/12345678/jail"));
    assert!(path.ends_with("12345678/root/firecracker.socket.vsock"));
    assert_eq!(jailer_chroot_base_dir(chroot), PathBuf::from("/c/jail"));
}

#[tokio::test]
async fn cids_are_unique_per_allocation() {
    let runtime = runtime();
    let first = runtime.allocate_cid().await;
    let second = runtime.allocate_cid().await;
    assert_eq!(second, first + 1);
    let dir = temp_dir();
    runtime
        .handles
        .lock()
        .await
        .insert("w".to_string(), handle("w", second + 1, &dir));
    assert_eq!(runtime.allocate_cid().await, second + 2);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn status_follows_the_tracked_handles() {
    let runtime = runtime();
    let dir = temp_dir();
    assert_eq!(runtime.inspect_status("w").await.unwrap(), "failed");
    runtime
        .handles
        .lock()
        .await
        .insert("w".to_string(), handle("w", 1, &dir));
    assert_eq!(runtime.inspect_status("w").await.unwrap(), "running");
    runtime
        .handles
        .lock()
        .await
        .get_mut("w")
        .unwrap()
        .jailer_pid = u32::MAX;
    assert_eq!(runtime.inspect_status("w").await.unwrap(), "failed");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn stats_read_cgroup_and_metrics_files() {
    let runtime = runtime();
    let dir = temp_dir();
    std::fs::create_dir_all(dir.join("cgroup")).unwrap();
    std::fs::write(dir.join("cgroup/memory.current"), "2048\n").unwrap();
    std::fs::write(dir.join("cgroup/cpu.stat"), "usage_usec 100\nuser_usec 5\n").unwrap();
    std::fs::write(
        dir.join("metrics.fifo"),
        "{\"net\":{\"rx_bytes_count\":1,\"tx_bytes_count\":2}}\n{\"net\":{\"rx_bytes_count\":10,\"tx_bytes_count\":20}}\n",
    )
    .unwrap();
    runtime
        .handles
        .lock()
        .await
        .insert("w".to_string(), handle("w", 1, &dir));

    let first = runtime.stats("w").await.unwrap();
    assert_eq!(first.memory_usage_bytes, Some(2048));
    assert_eq!(first.network_rx_bytes, Some(10));
    assert_eq!(first.network_tx_bytes, Some(20));
    assert!(first.cpu_usage_percent.is_none());

    std::fs::write(dir.join("cgroup/cpu.stat"), "usage_usec 200\n").unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    let second = runtime.stats("w").await.unwrap();
    assert!(second.cpu_usage_percent.unwrap() > 0.0);

    let unknown = runtime.stats("missing").await.unwrap();
    assert!(unknown.memory_usage_bytes.is_none());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn missing_cgroup_files_yield_no_samples() {
    let dir = temp_dir();
    assert!(read_memory_usage_bytes(&dir).await.is_none());
    assert!(read_cgroup_u64(&dir, "cpu.stat", "usage_usec")
        .await
        .is_none());
    assert!(read_network_bytes(&dir.join("none")).await.is_none());
    std::fs::write(dir.join("cpu.stat"), "other 1\n").unwrap();
    assert!(read_cgroup_u64(&dir, "cpu.stat", "usage_usec")
        .await
        .is_none());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn unsupported_lifecycle_calls_are_noops() {
    let runtime = runtime();
    runtime.stop_workload("missing").await.unwrap();
    runtime.check_dns_liveness().await;
    assert!(runtime.exec("missing").await.is_err());
}

async fn serve_vsock(chroot: &Path, reply: &'static [u8]) {
    serve_vsock_bytes(chroot, reply.to_vec()).await;
}

async fn serve_vsock_bytes(chroot: &Path, reply: Vec<u8>) {
    let path = vsock_uds_path(chroot);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let listener = tokio::net::UnixListener::bind(&path).unwrap();
    tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut request = [0u8; 64];
        let read = socket.read(&mut request).await.unwrap();
        assert!(request[..read].starts_with(b"CONNECT "));
        let _ = socket.write_all(&reply).await;
    });
}

#[tokio::test]
async fn oversized_guest_usage_replies_are_rejected_without_buffering_them() {
    let dir = temp_dir();
    let mut reply = b"OK 1\n".to_vec();
    reply.extend(std::iter::repeat_n(
        b'x',
        2 * GUEST_USAGE_MAX_BYTES as usize,
    ));
    serve_vsock_bytes(&dir, reply).await;

    let error = query_volume_usage(&dir).await.unwrap_err().to_string();

    assert!(error.contains("exceeds"), "{error}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn guest_usage_within_the_limit_is_parsed() {
    let dir = temp_dir();
    serve_vsock(&dir, b"OK 1\n[]").await;

    assert!(query_volume_usage(&dir).await.unwrap().is_empty());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn vsock_handshake_accepts_ok_and_rejects_refusals() {
    let dir = temp_dir();
    serve_vsock(&dir, b"OK 1\npayload").await;
    let mut stream = connect_guest_vsock(&dir, 10001).await.unwrap();
    let mut rest = Vec::new();
    stream.read_to_end(&mut rest).await.unwrap();
    assert_eq!(rest, b"payload");

    let refusing = temp_dir();
    serve_vsock(&refusing, b"NO\n").await;
    assert!(connect_guest_vsock(&refusing, 10001).await.is_err());
    let unserved = temp_dir();
    assert!(connect_guest_vsock(&unserved, 1).await.is_err());
    for directory in [dir, refusing, unserved] {
        std::fs::remove_dir_all(&directory).unwrap();
    }
}

#[tokio::test]
async fn guest_shutdown_is_requested_on_its_own_vsock_port() {
    let dir = temp_dir();
    let path = vsock_uds_path(&dir);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let listener = tokio::net::UnixListener::bind(&path).unwrap();
    let served = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut request = [0u8; 64];
        let read = socket.read(&mut request).await.unwrap();
        socket.write_all(b"OK 4\n").await.unwrap();
        request[..read].to_vec()
    });

    request_guest_shutdown(&dir).await.unwrap();

    assert_eq!(served.await.unwrap(), b"CONNECT 10004\n");
    let unserved = temp_dir();
    assert!(request_guest_shutdown(&unserved).await.is_err());
    for directory in [dir, unserved] {
        std::fs::remove_dir_all(&directory).unwrap();
    }
}

#[tokio::test]
async fn exec_session_opens_the_exec_vsock_port() {
    let runtime = runtime();
    let dir = temp_dir();
    serve_vsock(&dir, b"OK 2\n").await;
    runtime
        .handles
        .lock()
        .await
        .insert("w".to_string(), handle("w", 1, &dir));
    assert!(runtime.exec("w").await.is_ok());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn log_stream_relays_guest_output_and_reports_failures() {
    use futures_util::StreamExt;
    let dir = temp_dir();
    serve_vsock(&dir, b"OK 1\nhello").await;
    let stream = vsock_log_stream(dir.clone(), "w".to_string());
    futures_util::pin_mut!(stream);
    let chunk = stream.next().await.unwrap().unwrap();
    assert_eq!(&chunk[..], b"hello");
    assert!(stream.next().await.is_none());

    let failing = vsock_log_stream(dir.clone(), "missing".to_string());
    futures_util::pin_mut!(failing);
    assert!(failing.next().await.unwrap().is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}

use crate::spec::{PortMapping, PortProtocol};
use crate::testing::FakeTools;

fn spec_with_ports(ports: Option<Vec<PortMapping>>, cidr: Option<&str>) -> WorkloadSpec {
    WorkloadSpec {
        workload_id: "w-1".to_string(),
        image: "img".to_string(),
        cpu_millicores: 100,
        cpu_limit_millicores: 100,
        memory_bytes: 1,
        memory_limit_bytes: 1,
        env_vars: None,
        ports,
        volume_mounts: None,
        resource_group_id: None,
        resource_group_cidr: cidr.map(str::to_string),
        guest_ip: None,
        vm_spec: None,
        function: None,
    }
}

fn port(
    container: u16,
    protocol: Option<PortProtocol>,
    rg: Option<u16>,
    node: Option<u16>,
) -> PortMapping {
    PortMapping {
        container_port: container,
        protocol,
        rg_port: rg,
        node_port: node,
    }
}

#[tokio::test]
async fn workloads_without_ports_add_no_rules() {
    let tools = FakeTools::install(&[("nft", "exit 0")]);

    apply_port_dnat("w-1", "10.0.0.2", &spec_with_ports(None, None))
        .await
        .unwrap();

    assert!(tools.calls("nft").is_empty());
}

#[tokio::test]
async fn node_and_group_ports_become_dnat_rules() {
    let tools = FakeTools::install(&[("nft", "exit 0")]);
    let spec = spec_with_ports(
        Some(vec![
            port(80, None, None, Some(30080)),
            port(53, Some(PortProtocol::Udp), Some(5353), None),
        ]),
        Some("10.20.0.0/24"),
    );

    apply_port_dnat("w-1", "10.20.0.5", &spec).await.unwrap();

    let calls = tools.calls("nft");
    assert_eq!(calls.len(), 2);
    assert!(calls[0].contains("tcp dport 30080 dnat to 10.20.0.5:80"));
    assert!(calls[1].contains("ip daddr 10.20.0.2 udp dport 5353 dnat to 10.20.0.5:53"));
}

#[tokio::test]
async fn nft_never_receives_script_metacharacters() {
    let tools = FakeTools::install(&[("nft", "exit 0")]);
    let spec = spec_with_ports(
        Some(vec![
            port(80, Some(PortProtocol::Tcp), Some(8080), Some(30080)),
            port(53, Some(PortProtocol::Udp), Some(5353), Some(30053)),
        ]),
        Some("10.20.0.0/24"),
    );

    apply_port_dnat("w-1", "10.20.0.5", &spec).await.unwrap();

    let calls = tools.calls("nft");
    assert_eq!(calls.len(), 4);
    for call in calls {
        assert!(!call.contains(['{', '}', ';', '\n']));
    }
}

#[tokio::test]
async fn group_ports_require_a_group_cidr() {
    let tools = FakeTools::install(&[("nft", "exit 0")]);
    let spec = spec_with_ports(Some(vec![port(80, None, Some(8080), None)]), None);

    let error = apply_port_dnat("w-1", "10.0.0.2", &spec)
        .await
        .unwrap_err()
        .to_string();

    assert!(error.contains("rg_port requires a resource group with a cidr"));
    assert!(tools.calls("nft").is_empty());
}

#[tokio::test]
async fn rule_failures_are_attributed_to_the_port_kind() {
    let _tools = FakeTools::install(&[("nft", "echo denied >&2\nexit 1")]);

    let node = spec_with_ports(Some(vec![port(80, None, None, Some(30080))]), None);
    let error = format!(
        "{:#}",
        apply_port_dnat("w", "10.0.0.2", &node).await.unwrap_err()
    );
    assert!(error.contains("Failed to add node port dnat rule"));

    let group = spec_with_ports(
        Some(vec![port(80, None, Some(80), None)]),
        Some("10.0.0.0/24"),
    );
    let error = format!(
        "{:#}",
        apply_port_dnat("w", "10.0.0.2", &group).await.unwrap_err()
    );
    assert!(error.contains("Failed to add rg port dnat rule"));
}

#[tokio::test]
async fn chroot_directories_are_removed_and_missing_ones_tolerated() {
    let dir = temp_dir();
    std::fs::create_dir_all(dir.join("jail/root")).unwrap();

    remove_chroot_dir(&dir).await.unwrap();

    assert!(!dir.exists());
    remove_chroot_dir(&dir).await.unwrap();
}

#[test]
fn jailer_arguments_are_derived_from_the_instance_and_manifest() {
    let manifest = LaunchManifest {
        cpu_weight: 20,
        cpu_quota_micros: 50_000,
        ..LaunchManifest::default()
    };

    let args = jailer_args("abc", Path::new("/c/abc"), 400_003, &manifest).join(" ");

    assert!(args.starts_with("--id abc --exec-file "));
    assert!(args.contains("--uid 400003 --gid 400003 --chroot-base-dir /c/abc/jail"));
    assert!(args.contains("--cgroup cpu.weight=20 --cgroup cpu.max=50000 100000"));
    assert!(args.ends_with("-- --api-sock firecracker.socket"));
}

#[tokio::test]
async fn files_are_staged_with_sparse_reflink_copies() {
    {
        let tools = FakeTools::install(&[("cp", "exit 0")]);
        reflink_copy(Path::new("/a"), Path::new("/b"))
            .await
            .unwrap();
        assert_eq!(
            tools.calls("cp"),
            vec!["--reflink=auto --sparse=always /a /b".to_string()]
        );
    }
    let _tools = FakeTools::install(&[("cp", "exit 1")]);
    assert!(reflink_copy(Path::new("/a"), Path::new("/b"))
        .await
        .is_err());
    assert!(stage_rootfs_into_jail(Path::new("/a"), Path::new("/jail"))
        .await
        .is_err());
}

#[test]
fn metrics_fifos_are_created_idempotently() {
    let path = std::env::temp_dir().join(format!("csfx-fifo-{}", uuid::Uuid::new_v4()));

    create_metrics_fifo(&path).unwrap();
    create_metrics_fifo(&path).unwrap();

    use std::os::unix::fs::FileTypeExt;
    assert!(std::fs::metadata(&path).unwrap().file_type().is_fifo());
    std::fs::remove_file(&path).ok();
}

#[tokio::test]
async fn unknown_jailer_ids_have_no_live_process() {
    assert_eq!(find_live_jailer_pid("csfx-no-such-jailer-id").await, None);
}

#[tokio::test]
async fn sidecar_metadata_is_absent_for_unwritten_directories() {
    let dir = std::env::temp_dir().join(format!("csfx-no-sidecar-{}", uuid::Uuid::new_v4()));
    assert!(vm_host::read_sidecar::<VmSidecarMetadata>(&dir)
        .await
        .is_none());
}
