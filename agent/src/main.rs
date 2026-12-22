use anyhow::Result;
use csfx_agent::{bootstrap, ceph, master_join, mgmt_up, rbd, ssh_control, vip_sync, vmm_launch};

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
