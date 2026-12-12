use super::pool_spec;
use super::types::CephCommand;
use crate::ceph::core::CephClient;
use anyhow::{anyhow, Context, Result};
use serde_json::Value;
use std::collections::BTreeSet;
use uuid::Uuid;

const MON_CAPS: &str = "profile rbd";

pub fn client_name(agent_id: Uuid) -> String {
    format!("csfx-node-{}", agent_id.simple())
}

pub fn osd_caps<'a>(specs: impl IntoIterator<Item = &'a str>) -> Result<String> {
    let mut caps = BTreeSet::new();
    for spec in specs {
        let (pool, namespace) = pool_spec::split(spec);
        pool_spec::namespaced(spec).map_err(|e| anyhow!(e))?;
        caps.insert(match namespace {
            Some(namespace) => format!("profile rbd pool={pool} namespace={namespace}"),
            None => format!("profile rbd pool={pool}"),
        });
    }
    if caps.is_empty() {
        return Err(anyhow!("a node key needs at least one pool"));
    }
    Ok(caps.into_iter().collect::<Vec<_>>().join(", "))
}

struct Entry {
    key: String,
    osd_caps: Option<String>,
}

fn parse_entry(output: &str) -> Result<Entry> {
    let entries: Value = serde_json::from_str(output).context("Invalid ceph auth output")?;
    let key = entries[0]["key"]
        .as_str()
        .ok_or_else(|| anyhow!("ceph returned no key"))?;
    Ok(Entry {
        key: key.to_string(),
        osd_caps: entries[0]["caps"]["osd"].as_str().map(str::to_string),
    })
}

fn auth(action: &str, agent_id: Uuid) -> CephCommand {
    CephCommand::new("auth")
        .arg(action)
        .arg(format!("client.{}", client_name(agent_id)))
}

pub async fn issue(client: &CephClient, agent_id: Uuid, osd_caps: &str) -> Result<String> {
    client.execute(auth("get-or-create", agent_id)).await?;
    let entry = parse_entry(&client.execute(auth("get", agent_id)).await?)?;
    if entry.osd_caps.as_deref() != Some(osd_caps) {
        let caps = auth("caps", agent_id)
            .arg("mon")
            .arg(MON_CAPS)
            .arg("osd")
            .arg(osd_caps);
        client.execute(caps).await?;
    }
    Ok(entry.key)
}

pub async fn revoke(client: &CephClient, agent_id: Uuid) -> Result<()> {
    client.execute(auth("rm", agent_id)).await.map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caps_cover_exactly_the_used_pools_and_namespaces() {
        let caps = osd_caps(["a/csfx", "a/csfx", "legacy"]).unwrap();
        assert_eq!(
            caps,
            "profile rbd pool=a namespace=csfx, profile rbd pool=legacy"
        );
    }

    #[test]
    fn hostile_or_missing_pools_yield_no_caps() {
        assert!(osd_caps(["a, allow *"]).is_err());
        assert!(osd_caps([]).is_err());
    }

    #[test]
    fn keys_are_read_from_auth_get() {
        let output = r#"[{"entity":"client.x","key":"QUJD","caps":{}}]"#;
        assert_eq!(parse_entry(output).unwrap().key, "QUJD");
        assert!(parse_entry("[]").is_err());
    }
}
