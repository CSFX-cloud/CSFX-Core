use serde::{Deserialize, Serialize};
use std::net::Ipv4Addr;

const VIP_ADDRESS_VAR: &str = "CSFX_VIP_ADDRESS";
const VIP_PREFIX_VAR: &str = "CSFX_VIP_PREFIX";
const VIP_ROUTER_ID_VAR: &str = "CSFX_VIP_ROUTER_ID";
const DEFAULT_VIP_PREFIX: u8 = 24;
const DEFAULT_VIP_ROUTER_ID: u8 = 51;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClusterVip {
    pub address: String,
    pub prefix_length: u8,
    pub router_id: u8,
}

impl ClusterVip {
    pub fn validated(self) -> Result<Self, &'static str> {
        let usable = self
            .address
            .parse::<Ipv4Addr>()
            .is_ok_and(|ip| !(ip.is_loopback() || ip.is_unspecified() || ip.is_multicast()));
        if !usable {
            return Err("address must be a unicast ipv4 address");
        }
        if !(8..=30).contains(&self.prefix_length) {
            return Err("prefix_length must be between 8 and 30");
        }
        if self.router_id == 0 {
            return Err("router_id must be between 1 and 255");
        }
        Ok(self)
    }

    pub fn from_env() -> Option<Self> {
        Self::from_values(
            std::env::var(VIP_ADDRESS_VAR).ok(),
            std::env::var(VIP_PREFIX_VAR).ok(),
            std::env::var(VIP_ROUTER_ID_VAR).ok(),
        )
    }

    pub fn from_values(
        address: Option<String>,
        prefix_length: Option<String>,
        router_id: Option<String>,
    ) -> Option<Self> {
        let address = address.filter(|value| !value.is_empty())?;
        Some(Self {
            address,
            prefix_length: parse_or(prefix_length, DEFAULT_VIP_PREFIX),
            router_id: parse_or(router_id, DEFAULT_VIP_ROUTER_ID),
        })
    }
}

fn parse_or(value: Option<String>, default: u8) -> u8 {
    value.and_then(|raw| raw.parse().ok()).unwrap_or(default)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vip(address: &str, prefix_length: u8, router_id: u8) -> ClusterVip {
        ClusterVip {
            address: address.into(),
            prefix_length,
            router_id,
        }
    }

    #[test]
    fn validation_accepts_a_unicast_address() {
        assert!(vip("192.168.1.50", 24, 51).validated().is_ok());
    }

    #[test]
    fn validation_rejects_unusable_values() {
        assert!(vip("not-an-ip", 24, 51).validated().is_err());
        assert!(vip("127.0.0.1", 24, 51).validated().is_err());
        assert!(vip("0.0.0.0", 24, 51).validated().is_err());
        assert!(vip("224.0.0.1", 24, 51).validated().is_err());
        assert!(vip("192.168.1.50", 31, 51).validated().is_err());
        assert!(vip("192.168.1.50", 24, 0).validated().is_err());
    }

    #[test]
    fn vip_defaults_apply_when_only_the_address_is_set() {
        let vip = ClusterVip::from_values(Some("192.168.1.50".into()), None, None).unwrap();
        assert_eq!(vip.prefix_length, 24);
        assert_eq!(vip.router_id, 51);
    }

    #[test]
    fn vip_is_absent_without_an_address() {
        assert!(ClusterVip::from_values(None, Some("16".into()), None).is_none());
        assert!(ClusterVip::from_values(Some(String::new()), None, None).is_none());
    }

    #[test]
    fn vip_uses_explicit_values() {
        let vip =
            ClusterVip::from_values(Some("10.0.0.5".into()), Some("16".into()), Some("7".into()))
                .unwrap();
        assert_eq!((vip.prefix_length, vip.router_id), (16, 7));
    }

    static ENVIRONMENT_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn vip_is_read_from_the_environment() {
        let _guard = ENVIRONMENT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let saved: Vec<_> = [VIP_ADDRESS_VAR, VIP_PREFIX_VAR, VIP_ROUTER_ID_VAR]
            .iter()
            .map(|name| (*name, std::env::var(name).ok()))
            .collect();
        std::env::remove_var(VIP_ADDRESS_VAR);
        assert!(ClusterVip::from_env().is_none());
        std::env::set_var(VIP_ADDRESS_VAR, "10.1.2.3");
        std::env::set_var(VIP_PREFIX_VAR, "20");
        std::env::remove_var(VIP_ROUTER_ID_VAR);
        let vip = ClusterVip::from_env().unwrap();
        assert_eq!(
            (vip.address.as_str(), vip.prefix_length, vip.router_id),
            ("10.1.2.3", 20, 51)
        );
        for (name, value) in saved {
            match value {
                Some(value) => std::env::set_var(name, value),
                None => std::env::remove_var(name),
            }
        }
    }
}
