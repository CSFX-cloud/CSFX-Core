use anyhow::{Context, Result};
use tracing::{info, warn};

use crate::container::{CONTAINER_BUNDLE_PATH, CONTAINER_ROOTFS_DIR};
use crate::mmds::{MMDS_BOOTSTRAP_IP, MMDS_BOOTSTRAP_NETMASK, MmdsNetwork};

pub(crate) const RESOLV_CONF_PATH: &str = "/etc/resolv.conf";

pub(crate) fn bring_up_interface(name: &str) -> Result<()> {
    let socket_fd = unsafe { libc::socket(libc::AF_INET, libc::SOCK_DGRAM, 0) };
    if socket_fd < 0 {
        return Err(std::io::Error::last_os_error().into());
    }

    let mut request: libc::ifreq = unsafe { std::mem::zeroed() };
    for (dest, src) in request.ifr_name.iter_mut().zip(name.as_bytes()) {
        *dest = *src as libc::c_char;
    }

    let result = unsafe {
        if libc::ioctl(socket_fd, libc::SIOCGIFFLAGS as _, &mut request) < 0 {
            libc::close(socket_fd);
            return Err(std::io::Error::last_os_error().into());
        }

        request.ifr_ifru.ifru_flags |= (libc::IFF_UP | libc::IFF_RUNNING) as libc::c_short;

        let set_result = libc::ioctl(socket_fd, libc::SIOCSIFFLAGS as _, &request);
        libc::close(socket_fd);
        set_result
    };

    if result < 0 {
        return Err(std::io::Error::last_os_error().into());
    }

    Ok(())
}

pub(crate) fn assign_bootstrap_address(iface: &str) -> Result<()> {
    let socket_fd = unsafe { libc::socket(libc::AF_INET, libc::SOCK_DGRAM, 0) };
    if socket_fd < 0 {
        return Err(std::io::Error::last_os_error().into());
    }

    let result = (|| -> Result<()> {
        set_ifreq_addr(socket_fd, iface, libc::SIOCSIFADDR, MMDS_BOOTSTRAP_IP)
            .context("SIOCSIFADDR failed")?;
        set_ifreq_addr(
            socket_fd,
            iface,
            libc::SIOCSIFNETMASK,
            MMDS_BOOTSTRAP_NETMASK,
        )
        .context("SIOCSIFNETMASK failed")?;
        Ok(())
    })();

    unsafe {
        libc::close(socket_fd);
    }
    result?;

    info!(iface = %iface, ip = %MMDS_BOOTSTRAP_IP, "mmds bootstrap address assigned");
    Ok(())
}

pub(crate) fn configure_network(iface: &str, network: &MmdsNetwork) -> Result<()> {
    let ip: std::net::Ipv4Addr = network.ip.parse().context("invalid guest ip")?;
    let prefix: u32 = network.prefix.parse().context("invalid guest prefix")?;
    let netmask = prefix_to_netmask(prefix)?;

    let socket_fd = unsafe { libc::socket(libc::AF_INET, libc::SOCK_DGRAM, 0) };
    if socket_fd < 0 {
        return Err(std::io::Error::last_os_error().into());
    }

    let result = (|| -> Result<()> {
        set_ifreq_addr(socket_fd, iface, libc::SIOCSIFADDR, ip)?;
        set_ifreq_addr(socket_fd, iface, libc::SIOCSIFNETMASK, netmask)?;
        Ok(())
    })();

    unsafe {
        libc::close(socket_fd);
    }
    result?;

    if let Some(gateway) = &network.gateway {
        let gateway: std::net::Ipv4Addr = gateway.parse().context("invalid gateway ip")?;
        add_default_route(gateway)?;
    }

    if let Some(dns) = &network.dns {
        write_resolv_conf(dns, network.search.as_deref())?;
    }

    info!(iface = %iface, ip = %ip, prefix = prefix, "Guest network configured");
    Ok(())
}

pub(crate) fn write_container_etc_hosts() {
    let path = std::path::Path::new(CONTAINER_BUNDLE_PATH)
        .join(CONTAINER_ROOTFS_DIR)
        .join("etc/hosts");
    let contents = "127.0.0.1\tlocalhost\n::1\tlocalhost\n";
    if let Err(e) = std::fs::write(&path, contents) {
        warn!(path = ?path, error = %e, "Failed to write container /etc/hosts");
    }
}

pub(crate) fn write_resolv_conf(dns: &str, search: Option<&str>) -> Result<()> {
    let contents = match search {
        Some(search) => format!("nameserver {}\nsearch {}\n", dns, search),
        None => format!("nameserver {}\n", dns),
    };

    std::fs::create_dir_all("/etc").context("Failed to create /etc")?;
    std::fs::write(RESOLV_CONF_PATH, &contents).context("Failed to write guest resolv.conf")?;

    let container_resolv_conf = std::path::Path::new(CONTAINER_BUNDLE_PATH)
        .join(CONTAINER_ROOTFS_DIR)
        .join("etc/resolv.conf");
    std::fs::create_dir_all(container_resolv_conf.parent().unwrap())
        .context("Failed to create container /etc")?;
    std::fs::write(&container_resolv_conf, &contents).context("Failed to write resolv.conf")
}

pub(crate) fn prefix_to_netmask(prefix: u32) -> Result<std::net::Ipv4Addr> {
    if prefix > 32 {
        anyhow::bail!("invalid prefix length {}", prefix);
    }
    let bits: u32 = if prefix == 0 {
        0
    } else {
        !0u32 << (32 - prefix)
    };
    Ok(std::net::Ipv4Addr::from(bits))
}

pub(crate) fn set_ifreq_addr(
    socket_fd: libc::c_int,
    iface: &str,
    request_code: libc::c_ulong,
    addr: std::net::Ipv4Addr,
) -> Result<()> {
    let mut request: libc::ifreq = unsafe { std::mem::zeroed() };
    for (dest, src) in request.ifr_name.iter_mut().zip(iface.as_bytes()) {
        *dest = *src as libc::c_char;
    }

    let sockaddr = ipv4_to_sockaddr(addr);
    unsafe {
        std::ptr::copy_nonoverlapping(
            &sockaddr as *const libc::sockaddr_in as *const u8,
            &mut request.ifr_ifru.ifru_addr as *mut libc::sockaddr as *mut u8,
            std::mem::size_of::<libc::sockaddr_in>(),
        );

        if libc::ioctl(socket_fd, request_code as _, &request) < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
    }

    Ok(())
}

pub(crate) fn add_host_route(dest: std::net::Ipv4Addr, iface: &str) -> Result<()> {
    let socket_fd = unsafe { libc::socket(libc::AF_INET, libc::SOCK_DGRAM, 0) };
    if socket_fd < 0 {
        return Err(std::io::Error::last_os_error().into());
    }

    let mut iface_name = [0 as libc::c_char; libc::IFNAMSIZ];
    for (dst, src) in iface_name.iter_mut().zip(iface.as_bytes()) {
        *dst = *src as libc::c_char;
    }

    let mut route: libc::rtentry = unsafe { std::mem::zeroed() };
    route.rt_dst = ipv4_to_sockaddr_storage(dest);
    route.rt_genmask = ipv4_to_sockaddr_storage(std::net::Ipv4Addr::new(255, 255, 255, 255));
    route.rt_flags = (libc::RTF_UP | libc::RTF_HOST) as libc::c_ushort;
    route.rt_dev = iface_name.as_mut_ptr();

    let result = unsafe { libc::ioctl(socket_fd, libc::SIOCADDRT as _, &route) };
    unsafe {
        libc::close(socket_fd);
    }

    if result < 0 {
        return Err(std::io::Error::last_os_error().into());
    }

    Ok(())
}

pub(crate) fn add_default_route(gateway: std::net::Ipv4Addr) -> Result<()> {
    let socket_fd = unsafe { libc::socket(libc::AF_INET, libc::SOCK_DGRAM, 0) };
    if socket_fd < 0 {
        return Err(std::io::Error::last_os_error().into());
    }

    let mut route: libc::rtentry = unsafe { std::mem::zeroed() };
    route.rt_dst = ipv4_to_sockaddr_storage(std::net::Ipv4Addr::UNSPECIFIED);
    route.rt_genmask = ipv4_to_sockaddr_storage(std::net::Ipv4Addr::UNSPECIFIED);
    route.rt_gateway = ipv4_to_sockaddr_storage(gateway);
    route.rt_flags = (libc::RTF_UP | libc::RTF_GATEWAY) as libc::c_ushort;

    let result = unsafe { libc::ioctl(socket_fd, libc::SIOCADDRT as _, &route) };
    unsafe {
        libc::close(socket_fd);
    }

    if result < 0 {
        return Err(std::io::Error::last_os_error().into());
    }

    Ok(())
}

pub(crate) fn ipv4_to_sockaddr(addr: std::net::Ipv4Addr) -> libc::sockaddr_in {
    libc::sockaddr_in {
        sin_family: libc::AF_INET as libc::sa_family_t,
        sin_port: 0,
        sin_addr: libc::in_addr {
            s_addr: u32::from_ne_bytes(addr.octets()),
        },
        sin_zero: [0; 8],
    }
}

pub(crate) fn ipv4_to_sockaddr_storage(addr: std::net::Ipv4Addr) -> libc::sockaddr {
    let sockaddr_in = ipv4_to_sockaddr(addr);
    let mut sockaddr: libc::sockaddr = unsafe { std::mem::zeroed() };
    unsafe {
        std::ptr::copy_nonoverlapping(
            &sockaddr_in as *const libc::sockaddr_in as *const u8,
            &mut sockaddr as *mut libc::sockaddr as *mut u8,
            std::mem::size_of::<libc::sockaddr_in>(),
        );
    }
    sockaddr
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sockaddr_holds_octets_in_network_order() {
        let sockaddr = ipv4_to_sockaddr(std::net::Ipv4Addr::new(169, 254, 169, 2));
        assert_eq!(sockaddr.sin_addr.s_addr.to_ne_bytes(), [169, 254, 169, 2]);
        assert_eq!(sockaddr.sin_family, libc::AF_INET as libc::sa_family_t);

        let netmask = ipv4_to_sockaddr(prefix_to_netmask(16).unwrap());
        assert_eq!(netmask.sin_addr.s_addr.to_ne_bytes(), [255, 255, 0, 0]);
    }

    #[test]
    fn netmask_follows_the_prefix_length() {
        assert_eq!(
            prefix_to_netmask(0).unwrap(),
            std::net::Ipv4Addr::UNSPECIFIED
        );
        assert_eq!(
            prefix_to_netmask(24).unwrap(),
            std::net::Ipv4Addr::new(255, 255, 255, 0)
        );
        assert_eq!(
            prefix_to_netmask(32).unwrap(),
            std::net::Ipv4Addr::BROADCAST
        );
        assert!(prefix_to_netmask(33).is_err());
    }

    #[test]
    fn generic_sockaddr_keeps_the_inet_layout() {
        let sockaddr = ipv4_to_sockaddr_storage(std::net::Ipv4Addr::new(10, 0, 0, 1));
        assert_eq!(sockaddr.sa_family, libc::AF_INET as libc::sa_family_t);
        assert_eq!(
            sockaddr.sa_data[2..6]
                .iter()
                .map(|b| *b as u8)
                .collect::<Vec<_>>(),
            [10, 0, 0, 1]
        );
    }
}
