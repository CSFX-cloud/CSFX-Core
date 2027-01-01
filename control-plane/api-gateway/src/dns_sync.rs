use entity::entities::{
    agents, dns_records, ingress_gateways, ingress_routes, resource_groups, site_domains, sites,
    workloads,
};
use etcd_client::{Client, GetOptions};
use sea_orm::{ColumnTrait, DatabaseConnection, DbErr, EntityTrait, QueryFilter};
use std::collections::{BTreeMap, HashMap};
use uuid::Uuid;

use crate::hostname_policy::is_platform_name;
use crate::ingress_sync::{apply_diff, EntryDiff};

const SKYDNS_ROOT: &str = "/skydns";
const RECORD_TTL: u32 = 30;
const DEFAULT_ZONE: &str = "csfx.internal";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GatewayAddress {
    pub id: Uuid,
    pub endpoint: String,
    pub address: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlatformRecord {
    pub hostname: String,
    pub addresses: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SiteHost {
    pub hostname: String,
    pub gateway_id: Option<Uuid>,
    pub edge_address: Option<String>,
}

pub fn platform_hostname(zone: &str) -> String {
    std::env::var("CSFX_PLATFORM_HOSTNAME")
        .ok()
        .map(|name| name.trim().trim_matches('.').to_ascii_lowercase())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| format!("console.{zone}"))
}

pub fn storage_hostname(zone: &str) -> String {
    format!("s3.{zone}")
}

pub fn reserved_hostnames(zone: &str) -> [String; 2] {
    [platform_hostname(zone), storage_hostname(zone)]
}

pub fn database_zone(zone: &str) -> String {
    format!("db.{zone}")
}

pub fn unclaimable_hostnames(zone: &str) -> [String; 3] {
    let [platform, storage] = reserved_hostnames(zone);
    [platform, storage, database_zone(zone)]
}

pub fn zone_from_env() -> String {
    std::env::var("CSFX_LOCAL_ZONE")
        .ok()
        .map(|zone| zone.trim().trim_matches('.').to_ascii_lowercase())
        .filter(|zone| !zone.is_empty())
        .unwrap_or_else(|| DEFAULT_ZONE.to_string())
}

pub fn servers_from_env() -> Vec<String> {
    std::env::var("CSFX_LOCAL_DNS_ADDRESSES")
        .map(|value| {
            value
                .split(',')
                .map(str::trim)
                .filter(|address| !address.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

pub fn in_zone(hostname: &str, zone: &str) -> bool {
    hostname
        .strip_suffix(zone)
        .is_some_and(|prefix| prefix.ends_with('.'))
}

pub fn zone_prefix(zone: &str) -> String {
    format!("{SKYDNS_ROOT}/{}/", reversed_labels(zone))
}

fn reversed_labels(name: &str) -> String {
    let mut labels: Vec<&str> = name.split('.').collect();
    labels.reverse();
    labels.join("/")
}

pub fn record_key(hostname: &str) -> String {
    record_key_at(hostname, 1)
}

fn record_key_at(hostname: &str, position: usize) -> String {
    format!("{SKYDNS_ROOT}/{}/x{position}", reversed_labels(hostname))
}

fn record_value(target: &str, ttl: u32) -> String {
    serde_json::json!({ "host": target, "ttl": ttl }).to_string()
}

pub fn desired_records(
    zone: &str,
    gateways: &[GatewayAddress],
    routes: &[ingress_routes::Model],
    site_hosts: &[SiteHost],
    manual: &[dns_records::Model],
    platforms: &[PlatformRecord],
) -> BTreeMap<String, String> {
    let by_id: HashMap<Uuid, &GatewayAddress> = gateways
        .iter()
        .map(|gateway| (gateway.id, gateway))
        .collect();
    let reserved: Vec<&str> = platforms
        .iter()
        .map(|platform| platform.hostname.as_str())
        .collect();
    let publishable =
        |hostname: &str| in_zone(hostname, zone) && !is_platform_name(hostname, &reserved);
    let mut records: BTreeMap<String, String> = manual
        .iter()
        .filter(|record| publishable(&record.name))
        .map(|record| {
            let ttl = u32::try_from(record.ttl).unwrap_or(RECORD_TTL);
            (record_key(&record.name), record_value(&record.value, ttl))
        })
        .collect();
    records.extend(
        gateways
            .iter()
            .filter(|gateway| publishable(&gateway.endpoint))
            .map(|gateway| {
                (
                    record_key(&gateway.endpoint),
                    record_value(&gateway.address, RECORD_TTL),
                )
            }),
    );
    for route in routes.iter().filter(|route| publishable(&route.hostname)) {
        let Some(gateway) = route.gateway_id.and_then(|id| by_id.get(&id)) else {
            continue;
        };
        records.insert(
            record_key(&route.hostname),
            record_value(&gateway.address, RECORD_TTL),
        );
    }
    for host in site_hosts.iter().filter(|host| publishable(&host.hostname)) {
        let Some(address) = site_host_address(host, &by_id) else {
            continue;
        };
        records.insert(
            record_key(&host.hostname),
            record_value(address, RECORD_TTL),
        );
    }
    records.extend(
        platforms
            .iter()
            .filter(|platform| in_zone(&platform.hostname, zone))
            .flat_map(platform_records),
    );
    records
}

fn site_host_address<'a>(
    host: &'a SiteHost,
    gateways: &HashMap<Uuid, &'a GatewayAddress>,
) -> Option<&'a str> {
    match host.gateway_id {
        Some(id) => gateways.get(&id).map(|gateway| gateway.address.as_str()),
        None => host.edge_address.as_deref(),
    }
}

fn platform_records(platform: &PlatformRecord) -> Vec<(String, String)> {
    let mut addresses: Vec<&String> = platform.addresses.iter().collect();
    addresses.sort();
    addresses.dedup();
    addresses
        .into_iter()
        .enumerate()
        .map(|(index, address)| {
            (
                record_key_at(&platform.hostname, index + 1),
                record_value(address, RECORD_TTL),
            )
        })
        .collect()
}

pub fn diff_records(
    existing: &BTreeMap<String, String>,
    desired: &BTreeMap<String, String>,
) -> EntryDiff {
    let puts = desired
        .iter()
        .filter(|(key, value)| existing.get(*key) != Some(*value))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    let deletes = existing
        .keys()
        .filter(|key| !desired.contains_key(*key))
        .cloned()
        .collect();
    EntryDiff { puts, deletes }
}

pub async fn load_gateway_addresses(
    db: &DatabaseConnection,
    zone: &str,
) -> Result<Vec<GatewayAddress>, DbErr> {
    let gateways = ingress_gateways::Entity::find().all(db).await?;
    if gateways.is_empty() {
        return Ok(Vec::new());
    }
    let workloads = running_workloads(db, &gateways).await?;
    let agents = online_agents(db, &workloads).await?;
    let groups = group_names(db, &gateways).await?;

    Ok(gateways
        .into_iter()
        .filter_map(|gateway| {
            let workload = workloads.get(&gateway.workload_id?)?;
            let agent = agents.get(&workload.assigned_agent_id?)?;
            let group = groups.get(&gateway.resource_group_id)?;
            Some(GatewayAddress {
                id: gateway.id,
                endpoint: format!("{}.{group}.{zone}", gateway.name),
                address: agent.ip_address.clone()?,
            })
        })
        .collect())
}

pub async fn load_platform_addresses(db: &DatabaseConnection) -> Result<Vec<String>, DbErr> {
    let configured = std::env::var("CSFX_PLATFORM_ADDRESSES").unwrap_or_default();
    let addresses: Vec<String> = configured
        .split(',')
        .map(str::trim)
        .filter(|address| !address.is_empty())
        .map(str::to_string)
        .collect();
    if !addresses.is_empty() {
        return Ok(addresses);
    }
    Ok(agents::Entity::find()
        .filter(agents::Column::Role.eq(crate::routes::masters::ROLE_MASTER))
        .filter(agents::Column::Status.eq("Online"))
        .all(db)
        .await?
        .into_iter()
        .filter_map(|agent| agent.ip_address)
        .collect())
}

async fn running_workloads(
    db: &DatabaseConnection,
    gateways: &[ingress_gateways::Model],
) -> Result<HashMap<Uuid, workloads::Model>, DbErr> {
    let ids: Vec<Uuid> = gateways
        .iter()
        .filter_map(|gateway| gateway.workload_id)
        .collect();
    Ok(workloads::Entity::find()
        .filter(workloads::Column::Id.is_in(ids))
        .filter(workloads::Column::Status.eq("running"))
        .all(db)
        .await?
        .into_iter()
        .map(|workload| (workload.id, workload))
        .collect())
}

async fn online_agents(
    db: &DatabaseConnection,
    workloads: &HashMap<Uuid, workloads::Model>,
) -> Result<HashMap<Uuid, agents::Model>, DbErr> {
    let ids: Vec<Uuid> = workloads
        .values()
        .filter_map(|workload| workload.assigned_agent_id)
        .collect();
    Ok(agents::Entity::find()
        .filter(agents::Column::Id.is_in(ids))
        .filter(agents::Column::Status.eq("Online"))
        .all(db)
        .await?
        .into_iter()
        .map(|agent| (agent.id, agent))
        .collect())
}

async fn group_names(
    db: &DatabaseConnection,
    gateways: &[ingress_gateways::Model],
) -> Result<HashMap<Uuid, String>, DbErr> {
    let ids: Vec<Uuid> = gateways
        .iter()
        .map(|gateway| gateway.resource_group_id)
        .collect();
    Ok(resource_groups::Entity::find()
        .filter(resource_groups::Column::Id.is_in(ids))
        .all(db)
        .await?
        .into_iter()
        .map(|group| (group.id, group.name.to_ascii_lowercase()))
        .collect())
}

async fn existing_records(
    client: &mut Client,
    zone: &str,
) -> Result<BTreeMap<String, String>, etcd_client::Error> {
    let response = client
        .get(zone_prefix(zone), Some(GetOptions::new().with_prefix()))
        .await?;
    Ok(response
        .kvs()
        .iter()
        .filter_map(|kv| {
            Some((
                kv.key_str().ok()?.to_string(),
                kv.value_str().ok()?.to_string(),
            ))
        })
        .collect())
}

async fn load_site_hosts(db: &DatabaseConnection) -> Result<Vec<SiteHost>, DbErr> {
    if crate::ingress_sync::site_edge_backend().is_none() {
        return Ok(Vec::new());
    }
    let gateways: HashMap<Uuid, Option<Uuid>> = sites::Entity::find()
        .filter(sites::Column::Mode.eq("static"))
        .all(db)
        .await?
        .into_iter()
        .map(|site| (site.id, site.gateway_id))
        .collect();
    let edge_address = crate::ingress_sync::site_edge_address();
    Ok(site_domains::Entity::find()
        .filter(site_domains::Column::SiteId.is_in(gateways.keys().copied().collect::<Vec<_>>()))
        .all(db)
        .await?
        .into_iter()
        .filter(|domain| domain.kind != "internal")
        .filter_map(|domain| {
            Some(SiteHost {
                gateway_id: *gateways.get(&domain.site_id)?,
                edge_address: edge_address.clone(),
                hostname: domain.hostname,
            })
        })
        .collect())
}

pub async fn reconcile_once(
    db: &DatabaseConnection,
    client: &mut Client,
    zone: &str,
) -> anyhow::Result<EntryDiff> {
    let gateways = load_gateway_addresses(db, zone).await?;
    let routes = ingress_routes::Entity::find().all(db).await?;
    let site_hosts = load_site_hosts(db).await?;
    let manual = dns_records::Entity::find().all(db).await?;
    let addresses = load_platform_addresses(db).await?;
    let platforms = reserved_hostnames(zone).map(|hostname| PlatformRecord {
        hostname,
        addresses: addresses.clone(),
    });
    let desired = desired_records(zone, &gateways, &routes, &site_hosts, &manual, &platforms);
    let diff = diff_records(&existing_records(client, zone).await?, &desired);
    apply_diff(client, &diff).await?;
    Ok(diff)
}

#[cfg(test)]
mod tests;
