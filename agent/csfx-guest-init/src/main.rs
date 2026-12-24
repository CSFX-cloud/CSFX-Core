use anyhow::{Context, Result};
use nix::sys::reboot::set_cad_enabled;
use nix::sys::wait::WaitStatus;
use tokio::time::{Duration, timeout};
use tokio_vsock::{VMADDR_CID_ANY, VsockAddr, VsockListener};
use tracing::{debug, error, info, warn};

mod container;
mod exec;
mod function;
mod lifecycle;
mod logs;
mod mmds;
mod network;
mod profile;
mod pty;
mod usage;
mod volumes;

use container::{dump_failure_diagnostics, start_container};
use exec::serve_exec;
use lifecycle::{
    ShutdownSignals, mount_pseudo_filesystems, power_off, stop_container, wait_for_exit,
};
use logs::stream_logs;
use mmds::fetch_mmds_data;
use network::{add_host_route, assign_bootstrap_address, bring_up_interface, configure_network};
use usage::serve_usage;
use volumes::{flush_volumes, mount_volume};

pub(crate) const LOG_PORT: u32 = 10001;
pub(crate) const EXEC_PORT: u32 = 10002;
pub(crate) const USAGE_PORT: u32 = 10003;
pub(crate) const SHUTDOWN_PORT: u32 = 10004;
pub(crate) const LOG_DRAIN_TIMEOUT: Duration = Duration::from_secs(5);

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_target(false)
        .init();

    info!("csfx-guest-init starting");

    if let Err(e) = set_cad_enabled(false) {
        warn!(error = %e, "Failed to route ctrl-alt-del to init");
    }

    if let Err(e) = run().await {
        error!(error = ?e, "csfx-guest-init failed");
    }

    flush_volumes();
    power_off();
}

async fn run() -> Result<()> {
    debug!(
        stage = "mount_pseudo_filesystems",
        "Mounting pseudo filesystems"
    );
    mount_pseudo_filesystems();

    bring_up_interface("lo").context("Failed to bring up the loopback interface")?;

    debug!(
        stage = "bring_up_interface",
        iface = "eth0",
        "Bringing up network interface"
    );
    bring_up_interface("eth0").context("Failed to bring up network interface")?;

    debug!(
        stage = "assign_bootstrap_address",
        iface = "eth0",
        "Assigning mmds bootstrap address"
    );
    assign_bootstrap_address("eth0").context("Failed to assign mmds bootstrap address")?;

    add_host_route(std::net::Ipv4Addr::new(169, 254, 169, 254), "eth0")
        .context("Failed to add mmds route")?;
    info!("mmds route added");

    debug!(stage = "fetch_mmds_data", "Fetching mmds data");
    let mut mmds_data = fetch_mmds_data()
        .await
        .context("Failed to fetch mmds data")?;
    debug!(
        stage = "mmds_data_fetched",
        has_network = mmds_data.network.is_some(),
        volume_count = mmds_data.volumes.len(),
        env_count = mmds_data.env.len(),
        "mmds data fetched"
    );

    if let Some(network) = &mmds_data.network {
        debug!(stage = "configure_network", ip = %network.ip, prefix = %network.prefix, dns = ?network.dns, "Configuring guest network");
        configure_network("eth0", network).context("Failed to configure guest network")?;
    }

    for volume in &mmds_data.volumes {
        debug!(stage = "mount_volume", device = %volume.device, mount_path = %volume.mount_path, "Mounting volume");
        mount_volume(volume).with_context(|| {
            format!(
                "Failed to mount volume device={} mount_path={}",
                volume.device, volume.mount_path
            )
        })?;
    }

    let log_listener = VsockListener::bind(VsockAddr::new(VMADDR_CID_ANY, LOG_PORT))
        .context("Failed to bind vsock log port")?;
    let exec_listener = VsockListener::bind(VsockAddr::new(VMADDR_CID_ANY, EXEC_PORT))
        .context("Failed to bind vsock exec port")?;
    let usage_listener = VsockListener::bind(VsockAddr::new(VMADDR_CID_ANY, USAGE_PORT))
        .context("Failed to bind vsock usage port")?;
    let shutdown_listener = VsockListener::bind(VsockAddr::new(VMADDR_CID_ANY, SHUTDOWN_PORT))
        .context("Failed to bind vsock shutdown port")?;
    debug!(
        stage = "vsock_listeners_bound",
        log_port = LOG_PORT,
        exec_port = EXEC_PORT,
        "vsock listeners bound"
    );

    if let Some(function) = &mmds_data.function {
        debug!(stage = "prepare_function", "Preparing function runtime");
        mmds_data.env = function::prepare(function)
            .await
            .context("Failed to prepare the function")?;
    }

    debug!(
        stage = "start_container",
        "Starting container via libcontainer"
    );
    let (stdout_read, stderr_read, container_pid, stdout_write, stderr_write) =
        start_container(&mmds_data.env).await?;
    debug!(
        stage = "container_started",
        container_pid = container_pid.as_raw(),
        "Container process started"
    );

    let log_task = tokio::spawn(stream_logs(log_listener, stdout_read, stderr_read));
    tokio::spawn(serve_exec(exec_listener));
    tokio::spawn(serve_usage(usage_listener));

    let mut wait_task = tokio::task::spawn_blocking(move || wait_for_exit(container_pid));
    let mut shutdown = ShutdownSignals::register(shutdown_listener)?;

    let exit_status = tokio::select! {
        joined = &mut wait_task => joined,
        _ = shutdown.recv() => stop_container(container_pid, &mut wait_task).await,
    }
    .context("Container wait task panicked")?
    .context("Failed to wait on container process")?;
    info!(status = ?exit_status, "entrypoint exited");

    drop((stdout_write, stderr_write));
    if timeout(LOG_DRAIN_TIMEOUT, log_task).await.is_err() {
        warn!(
            drain_seconds = LOG_DRAIN_TIMEOUT.as_secs(),
            "log pipes still held open after exit, powering off"
        );
    }

    if !matches!(exit_status, WaitStatus::Exited(_, 0)) {
        dump_failure_diagnostics();
    }

    Ok(())
}
