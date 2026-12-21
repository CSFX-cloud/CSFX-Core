mod agent_stream;
mod arp;
mod backoff;
mod bootstrap;
mod ceph;
mod cgroup_stats;
mod cidr;
mod client;
mod cluster_secrets;
mod cmd;
mod config;
mod disks;
mod endpoint;
mod fence;
mod firecracker;
mod guest_guard;
mod heartbeat;
mod isolation;
mod join;
mod journal;
mod local_state;
mod loop_image;
mod master_join;
mod mgmt_up;
mod nftables;
mod pki;
mod proxy_ticket;
mod qemu;
mod rbd;
mod reconcile;
mod rg_dhcp;
mod rg_dns;
mod rg_dns_process;
mod rg_ipam;
mod rg_mesh;
mod rg_network;
mod runtime;
mod server;
mod spec;
mod ssh_control;
mod start_tracker;
mod state;
mod storage_cleanup;
mod system;
#[cfg(test)]
mod testing;
mod trace_relay;
mod update_watch;
mod vip_sync;
mod vm_host;
mod vmm_launch;
mod vmm_unit;
mod wg_identity;
mod wireguard;

use anyhow::Result;

#[tokio::main]
async fn main() -> Result<()> {
    rustls::crypto::ring::default_provider()
        .install_default()
        .expect("failed to install ring crypto provider");

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_target(false)
        .init();

    let mut args = std::env::args().skip(1);
    let command = args.next();
    if command.as_deref() == Some("--mgmt-up") {
        return mgmt_up::run().await;
    }
    if command.as_deref() == Some("--ssh-principals") {
        return ssh_control::print_principals(args.next());
    }
    if command.as_deref() == Some("--vmm-prepare") {
        return vmm_launch::prepare(args.next(), args.next());
    }
    if command.as_deref() == Some("--vmm-started") {
        return vmm_launch::started(args.next(), args.next());
    }
    if command.as_deref() == Some("--vmm-cleanup") {
        return vmm_launch::cleanup(args.next(), args.next());
    }
    if command.as_deref() == Some("--vmm-exec") {
        return vmm_launch::exec(args.next(), args.next());
    }
    if command.as_deref() == Some("--grow-filesystem") {
        return rbd::grow_filesystem_in_unit(args.next());
    }
    if command.as_deref() == Some("--rbd") {
        return rbd::run_in_unit(args.next(), args.next()).await;
    }
    if command.as_deref() == Some("--ceph") {
        return ceph::run_in_unit(args.next(), args.next()).await;
    }

    let join_ticket = bootstrap::join_ticket()?;
    let gateway_url = bootstrap::gateway_url(join_ticket.as_ref())?;
    match command.as_deref() {
        Some("--join-master") => master_join::run(&gateway_url).await,
        Some("--sync-vip") => vip_sync::run(&gateway_url).await,
        _ => bootstrap::run(gateway_url, join_ticket).await,
    }
}
