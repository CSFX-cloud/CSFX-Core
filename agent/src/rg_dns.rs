use anyhow::{Context, Result};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::fs;
use tokio::sync::Mutex;
use tracing::{info, warn};

const DNS_DIR: &str = "/var/lib/csfx-agent/dns";
const ZONE_TTL_SECS: u32 = 30;
static LAST_ZONE_SERIAL: AtomicU32 = AtomicU32::new(0);
const DEFAULT_LOCAL_ZONE: &str = "csfx.internal";
const FORWARD_CACHE_SECS: u32 = 10;

fn next_zone_serial() -> u32 {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() as u32);
    let previous = LAST_ZONE_SERIAL
        .try_update(Ordering::SeqCst, Ordering::SeqCst, |last| {
            Some(now.max(last.wrapping_add(1)))
        })
        .unwrap_or_else(|last| last);
    now.max(previous.wrapping_add(1))
}

pub fn zone_name(resource_group_id: &str) -> String {
    format!("svc.{}.internal", resource_group_id)
}

pub fn database_zone_name(resource_group_id: &str) -> String {
    format!("{}.db.{}", resource_group_id, local_zone())
}

fn zone_file_path(resource_group_id: &str) -> PathBuf {
    PathBuf::from(DNS_DIR).join(format!("{}.zone", resource_group_id))
}

pub fn corefile_path(resource_group_id: &str) -> PathBuf {
    PathBuf::from(DNS_DIR).join(format!("{}.Corefile", resource_group_id))
}

const MAX_SERVICE_NAME_LENGTH: usize = 63;

pub fn is_valid_service_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    let edge = |byte: &u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
    !bytes.is_empty()
        && bytes.len() <= MAX_SERVICE_NAME_LENGTH
        && bytes.first().is_some_and(edge)
        && bytes.last().is_some_and(edge)
        && bytes.iter().all(|byte| edge(byte) || *byte == b'-')
}

fn is_valid_record(service_name: &str, ip_address: &str) -> bool {
    is_valid_service_name(service_name) && ip_address.parse::<std::net::Ipv4Addr>().is_ok()
}

#[derive(Default)]
pub struct RgDnsRegistry {
    records: Mutex<HashMap<String, HashMap<String, String>>>,
}

impl RgDnsRegistry {
    pub fn new() -> Self {
        Self {
            records: Mutex::new(HashMap::new()),
        }
    }

    pub async fn upsert(
        &self,
        resource_group_id: &str,
        service_name: &str,
        ip_address: &str,
    ) -> Result<()> {
        if !is_valid_record(service_name, ip_address) {
            anyhow::bail!("Refusing dns record with an invalid service name or address");
        }
        let mut records = self.records.lock().await;
        let rg_records = records.entry(resource_group_id.to_string()).or_default();
        rg_records.insert(service_name.to_string(), ip_address.to_string());
        let snapshot = rg_records.clone();
        drop(records);

        write_zone_file(resource_group_id, &snapshot).await
    }

    pub async fn sync_services(
        &self,
        resource_group_id: &str,
        services: HashMap<String, String>,
    ) -> Result<()> {
        let mut records = self.records.lock().await;
        let rg_records = records.entry(resource_group_id.to_string()).or_default();

        let mut desired: HashMap<String, String> = rg_records
            .iter()
            .filter(|(name, _)| is_platform_record(name))
            .map(|(name, ip)| (name.clone(), ip.clone()))
            .collect();
        desired.extend(services.into_iter().filter(|(name, ip)| {
            let valid = is_valid_record(name, ip);
            if !valid {
                warn!(resource_group_id = %resource_group_id, "Skipping dns record with an invalid service name or address");
            }
            valid
        }));

        if *rg_records == desired {
            return Ok(());
        }
        *rg_records = desired.clone();
        drop(records);

        write_zone_file(resource_group_id, &desired).await
    }
}

fn is_platform_record(name: &str) -> bool {
    name == crate::rg_network::S3_SERVICE_NAME || name == crate::rg_network::PLATFORM_SERVICE_NAME
}

async fn write_zone_file(resource_group_id: &str, records: &HashMap<String, String>) -> Result<()> {
    fs::create_dir_all(DNS_DIR)
        .await
        .context("Failed to create dns zone directory")?;

    let zone = zone_name(resource_group_id);
    let mut contents = format!(
        "$TTL {ttl}\n@ IN SOA ns.{zone}. admin.{zone}. ( {serial} {ttl} {ttl} {ttl} {ttl} )\n@ IN NS ns.{zone}.\nns IN A 127.0.0.1\n",
        ttl = ZONE_TTL_SECS,
        zone = zone,
        serial = next_zone_serial(),
    );

    for (service_name, ip_address) in records {
        contents.push_str(&format!("{} IN A {}\n", service_name, ip_address));
    }

    let path = zone_file_path(resource_group_id);
    fs::write(&path, contents)
        .await
        .with_context(|| format!("Failed to write dns zone file {:?}", path))?;

    info!(resource_group_id = %resource_group_id, records = records.len(), "Resource group dns zone updated");
    Ok(())
}

async fn ensure_zone_file(resource_group_id: &str) -> Result<()> {
    let path = zone_file_path(resource_group_id);
    if fs::try_exists(&path).await.unwrap_or(false) {
        return Ok(());
    }
    write_zone_file(resource_group_id, &HashMap::new()).await
}

fn local_zone() -> String {
    std::env::var("CSFX_LOCAL_ZONE")
        .ok()
        .map(|value| value.trim().trim_matches('.').to_ascii_lowercase())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| DEFAULT_LOCAL_ZONE.to_string())
}

struct LocalForward {
    zone: String,
    servers: String,
}

fn local_forward_from_env() -> Option<LocalForward> {
    let servers = std::env::var("CSFX_LOCAL_DNS_SERVERS")
        .ok()
        .map(|value| {
            value
                .split(',')
                .map(str::trim)
                .collect::<Vec<_>>()
                .join(" ")
        })
        .filter(|value| !value.is_empty())?;
    Some(LocalForward {
        zone: local_zone(),
        servers,
    })
}

fn corefile_contents(
    zones: [&str; 2],
    listen_ip: &str,
    zone_path: &str,
    forward: Option<&LocalForward>,
) -> String {
    let [service_zone, database_zone] = zones;
    let mut contents = format!(
        "{service_zone}:53 {database_zone}:53 {{\n    bind {listen_ip}\n    file {zone_path}\n    reload 2s\n    log\n    errors\n}}\n"
    );
    contents.push_str(&format!(
        ".:53 {{\n    bind {listen_ip}\n    forward . /etc/resolv.conf\n    cache {FORWARD_CACHE_SECS}\n    errors\n}}\n"
    ));
    if let Some(forward) = forward {
        contents.push_str(&format!(
            "{}:53 {{\n    bind {listen_ip}\n    forward . {}\n    cache {FORWARD_CACHE_SECS}\n    errors\n}}\n",
            forward.zone, forward.servers
        ));
    }
    contents
}

pub async fn write_corefile(resource_group_id: &str, listen_ip: &str) -> Result<()> {
    fs::create_dir_all(DNS_DIR)
        .await
        .context("Failed to create dns zone directory")?;

    ensure_zone_file(resource_group_id).await?;

    let zone_path = zone_file_path(resource_group_id).display().to_string();
    let contents = corefile_contents(
        [
            &zone_name(resource_group_id),
            &database_zone_name(resource_group_id),
        ],
        listen_ip,
        &zone_path,
        local_forward_from_env().as_ref(),
    );

    let path = corefile_path(resource_group_id);
    fs::write(&path, contents)
        .await
        .with_context(|| format!("Failed to write corefile {:?}", path))?;

    Ok(())
}

pub async fn remove_zone_files(resource_group_id: &str) -> Result<()> {
    let zone_path = zone_file_path(resource_group_id);
    let corefile = corefile_path(resource_group_id);

    let _ = fs::remove_file(&zone_path).await;
    let _ = fs::remove_file(&corefile).await;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ZONES: [&str; 2] = ["svc.rg.internal", "rg.db.csfx.internal"];

    #[test]
    fn service_names_must_be_lowercase_dns_labels() {
        for valid in ["web", "db-1", "s3", "csfx"] {
            assert!(is_valid_service_name(valid), "{valid}");
        }
        for hostile in [
            "",
            "-a",
            "a-",
            "A",
            "a b",
            "a\n$INCLUDE x",
            "$ORIGIN",
            "a.b",
        ] {
            assert!(!is_valid_service_name(hostile), "{hostile:?}");
        }
        assert!(!is_valid_record("web", "10.0.0.1\n$INCLUDE x"));
        assert!(is_valid_record("web", "10.0.0.1"));
    }

    #[tokio::test]
    async fn invalid_records_never_reach_the_registry() {
        let registry = RgDnsRegistry::new();
        let rg = "rg-invalid-record-test";
        assert!(registry
            .upsert(rg, "web\n$ORIGIN x", "10.0.0.1")
            .await
            .is_err());
        assert!(registry.upsert(rg, "web", "not-an-ip").await.is_err());
        assert!(registry.records.lock().await.get(rg).is_none());
    }

    #[test]
    fn zone_serial_increases_on_every_call() {
        let first = next_zone_serial();
        let second = next_zone_serial();
        assert!(second > first);
    }

    #[test]
    fn corefile_without_platform_forward_still_forwards_everything_else() {
        let contents = corefile_contents(ZONES, "10.0.0.2", "/z/rg.zone", None);
        assert!(contents.contains("svc.rg.internal:53 rg.db.csfx.internal:53 {"));
        assert!(contents.contains("file /z/rg.zone"));
        assert!(contents.contains(".:53 {\n    bind 10.0.0.2\n    forward . /etc/resolv.conf"));
        assert!(!contents.contains("\ncsfx.internal:53"));
    }

    #[test]
    fn corefile_with_forward_adds_the_platform_zone_block() {
        let forward = LocalForward {
            zone: "csfx.internal".to_string(),
            servers: "192.168.1.10 192.168.1.11".to_string(),
        };
        let contents = corefile_contents(ZONES, "10.0.0.2", "/z/rg.zone", Some(&forward));
        assert!(contents.contains(
            "csfx.internal:53 {\n    bind 10.0.0.2\n    forward . 192.168.1.10 192.168.1.11"
        ));
        assert_eq!(contents.matches("bind 10.0.0.2").count(), 3);
    }

    #[test]
    fn zone_name_embeds_the_resource_group() {
        assert_eq!(zone_name("rg1"), "svc.rg1.internal");
        assert!(database_zone_name("rg1").starts_with("rg1.db."));
        assert!(corefile_path("rg1").ends_with("rg1.Corefile"));
        assert!(zone_file_path("rg1").ends_with("rg1.zone"));
    }

    #[test]
    fn only_s3_and_platform_records_are_platform_owned() {
        assert!(is_platform_record("s3"));
        assert!(is_platform_record("csfx"));
        assert!(!is_platform_record("web"));
    }
}
