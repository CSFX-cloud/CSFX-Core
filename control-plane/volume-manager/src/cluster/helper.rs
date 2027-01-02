use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use shared::helper_socket;
use uuid::Uuid;

use super::topology::{bucket_name, FailureDomain, OsdTree};

const TIB: f64 = (1u64 << 40) as f64;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OsdCounts {
    pub num_osds: u32,
    pub num_up_osds: u32,
    pub num_in_osds: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capacity {
    #[serde(default)]
    pub bytes_used: u64,
    #[serde(default)]
    pub bytes_total: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Health {
    pub status: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClusterStatus {
    #[serde(default)]
    pub quorum_names: Vec<String>,
    pub health: Health,
    pub osdmap: OsdCounts,
    #[serde(default)]
    pub pgmap: Capacity,
}

#[derive(Deserialize)]
struct MonDump {
    mons: Vec<MonEntry>,
}

#[derive(Deserialize)]
struct MonEntry {
    name: String,
}

async fn request(command: &str) -> Result<String> {
    let socket = helper_socket::path(helper_socket::CEPH_KEY_SOCKET)
        .ok_or_else(|| anyhow!("ceph key helper is not configured"))?;
    Ok(helper_socket::request(&socket, command).await?)
}

pub async fn fsid() -> Result<String> {
    let fsid = request("fsid").await?.trim().to_string();
    Uuid::parse_str(&fsid).context("ceph helper returned an invalid fsid")?;
    Ok(fsid)
}

pub async fn status() -> Result<ClusterStatus> {
    serde_json::from_str(&request("status").await?).context("Invalid ceph status output")
}

pub async fn mon_names() -> Result<Vec<String>> {
    parse_mon_names(&request("mon-ls").await?)
}

pub async fn osd_ids() -> Result<Vec<u32>> {
    serde_json::from_str(&request("osd-ls").await?).context("Invalid ceph osd ls output")
}

pub async fn osd_tree() -> Result<OsdTree> {
    serde_json::from_str(&request("osd-tree").await?).context("Invalid ceph osd df tree output")
}

pub async fn place_host(host: &str, zone: &str) -> Result<()> {
    request(&format!("host-zone {host} {}", bucket_name(zone)))
        .await
        .map(drop)
}

pub async fn pool_rules() -> Result<Vec<String>> {
    let rules = request("pool-rules").await?;
    Ok(rules.lines().map(str::to_string).collect())
}

pub async fn spread_pools_by(domain: FailureDomain) -> Result<()> {
    let domain = match domain {
        FailureDomain::Host => "host",
        FailureDomain::Zone => "zone",
    };
    request(&format!("pool-domain {domain}")).await.map(drop)
}

pub async fn osd_new(uuid: Uuid, key: &str) -> Result<u32> {
    request(&format!("osd-new {uuid} {key}"))
        .await?
        .trim()
        .parse()
        .context("ceph helper returned an invalid osd id")
}

pub async fn osd_out(id: u32) -> Result<()> {
    request(&format!("osd-out {id}")).await.map(drop)
}

pub async fn osd_in(id: u32) -> Result<()> {
    request(&format!("osd-in {id}")).await.map(drop)
}

pub async fn osd_safe_to_destroy(id: u32) -> Result<bool> {
    Ok(request(&format!("osd-safe {id}")).await?.trim() == "yes")
}

pub async fn osd_reweight(id: u32, bytes: u64) -> Result<()> {
    request(&format!("osd-reweight {id} {}", crush_weight(bytes)))
        .await
        .map(drop)
}

fn crush_weight(bytes: u64) -> String {
    format!("{:.5}", bytes as f64 / TIB)
}

pub async fn osd_purge(id: u32) -> Result<()> {
    request(&format!("osd-purge {id}")).await.map(drop)
}

pub async fn mon_remove(name: &str) -> Result<()> {
    request(&format!("mon-remove {name}")).await.map(drop)
}

pub async fn manager_keyring() -> Result<String> {
    let keyring = request("manager-key").await?;
    if !keyring.contains("key = ") {
        return Err(anyhow!("ceph helper returned no manager keyring"));
    }
    Ok(keyring)
}

fn parse_mon_names(raw: &str) -> Result<Vec<String>> {
    let dump: MonDump = serde_json::from_str(raw).context("Invalid ceph mon dump output")?;
    Ok(dump.mons.into_iter().map(|mon| mon.name).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_reports_quorum_osds_and_capacity() {
        let raw = r#"{
            "fsid": "f",
            "health": {"status": "HEALTH_WARN", "checks": {}},
            "quorum_names": ["ma", "mb"],
            "osdmap": {"epoch": 9, "num_osds": 3, "num_up_osds": 2, "num_in_osds": 3},
            "pgmap": {"bytes_used": 10, "bytes_avail": 90, "bytes_total": 100}
        }"#;
        let status: ClusterStatus = serde_json::from_str(raw).unwrap();
        assert_eq!(status.quorum_names, ["ma", "mb"]);
        assert_eq!(status.health.status, "HEALTH_WARN");
        assert_eq!(status.osdmap.num_up_osds, 2);
        assert_eq!(status.pgmap.bytes_total, 100);
    }

    #[test]
    fn crush_weights_are_capacities_in_tib() {
        assert_eq!(crush_weight(1 << 40), "1.00000");
        assert_eq!(crush_weight(16 << 30), "0.01562");
    }

    #[test]
    fn mon_dump_lists_every_monitor() {
        let raw = r#"{"epoch": 2, "mons": [{"rank": 0, "name": "ma"}, {"rank": 1, "name": "mb"}]}"#;
        assert_eq!(parse_mon_names(raw).unwrap(), ["ma", "mb"]);
        assert!(parse_mon_names("nope").is_err());
    }
}
