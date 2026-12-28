use super::{ENTRYPOINT_WEBSECURE, KEY_PREFIX, REDIRECT_MIDDLEWARE};
use crate::{dns_sync, vip::ClusterVip};
use std::collections::BTreeMap;

const CONSOLE_NAME: &str = "csfx-console";
const LOOPBACK_TRANSPORT: &str = "csfx-loopback";
const DEFAULT_GATEWAY_PORT: &str = "8000";

pub fn platform_entries() -> BTreeMap<String, String> {
    let mut hosts = dns_sync::reserved_hostnames(&dns_sync::zone_from_env()).to_vec();
    hosts.extend(ClusterVip::from_env().map(|vip| vip.address));
    let port = std::env::var("GATEWAY_PORT").unwrap_or_else(|_| DEFAULT_GATEWAY_PORT.to_string());
    let mut entries = redirect_entries();
    entries.extend(console_entries(&hosts, &port));
    entries
}

fn prefixed<const N: usize>(entries: [(String, String); N]) -> BTreeMap<String, String> {
    entries
        .into_iter()
        .map(|(key, value)| (format!("{KEY_PREFIX}{key}"), value))
        .collect()
}

fn redirect_entries() -> BTreeMap<String, String> {
    let base = format!("middlewares/{REDIRECT_MIDDLEWARE}/redirectScheme");
    prefixed([
        (format!("{base}/scheme"), "https".to_string()),
        (format!("{base}/permanent"), "true".to_string()),
    ])
}

pub(super) fn console_entries(hosts: &[String], port: &str) -> BTreeMap<String, String> {
    let rule = hosts
        .iter()
        .map(|host| format!("Host(`{host}`)"))
        .collect::<Vec<_>>()
        .join(" || ");
    let router = format!("routers/{CONSOLE_NAME}");
    let balancer = format!("services/{CONSOLE_NAME}/loadBalancer");
    prefixed([
        (format!("{router}/rule"), rule),
        (format!("{router}/service"), CONSOLE_NAME.to_string()),
        (
            format!("{router}/entryPoints/0"),
            ENTRYPOINT_WEBSECURE.to_string(),
        ),
        (format!("{router}/tls"), "true".to_string()),
        (
            format!("{balancer}/servers/0/url"),
            format!("https://127.0.0.1:{port}"),
        ),
        (
            format!("{balancer}/serversTransport"),
            LOOPBACK_TRANSPORT.to_string(),
        ),
        (
            format!("serversTransports/{LOOPBACK_TRANSPORT}/insecureSkipVerify"),
            "true".to_string(),
        ),
    ])
}
