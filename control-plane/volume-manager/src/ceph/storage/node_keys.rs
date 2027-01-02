use super::pool_spec;
use anyhow::{anyhow, Context, Result};
use serde_json::Value;
use shared::helper_socket;
use std::collections::BTreeSet;
use uuid::Uuid;

pub fn client_name(agent_id: Uuid) -> String {
    format!("csfx-node-{}", agent_id.simple())
}

pub fn pool_list<'a>(specs: impl IntoIterator<Item = &'a str>) -> Result<String> {
    let mut pools = BTreeSet::new();
    for spec in specs {
        pool_spec::namespaced(spec).map_err(|e| anyhow!(e))?;
        pools.insert(spec);
    }
    if pools.is_empty() {
        return Err(anyhow!("a node key needs at least one pool"));
    }
    Ok(pools.into_iter().collect::<Vec<_>>().join(","))
}

fn parse_key(output: &str) -> Result<String> {
    let entries: Value = serde_json::from_str(output).context("Invalid ceph auth output")?;
    entries[0]["key"]
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| anyhow!("ceph returned no key"))
}

pub(super) async fn request(command: String) -> Result<String> {
    let socket = helper_socket::path(helper_socket::CEPH_KEY_SOCKET)
        .ok_or_else(|| anyhow!("ceph key helper is not configured"))?;
    Ok(helper_socket::request(&socket, &command).await?)
}

pub async fn issue(agent_id: Uuid, pools: &str) -> Result<String> {
    parse_key(&request(format!("issue {} {pools}", agent_id.simple())).await?)
}

pub async fn revoke(agent_id: Uuid) -> Result<()> {
    request(format!("revoke {}", agent_id.simple()))
        .await
        .map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pools_are_listed_once_in_order() {
        let pools = pool_list(["b/csfx", "a", "b/csfx"]).unwrap();
        assert_eq!(pools, "a,b/csfx");
    }

    #[test]
    fn hostile_or_missing_pools_are_refused() {
        assert!(pool_list(["a, allow *"]).is_err());
        assert!(pool_list([]).is_err());
    }

    #[test]
    fn keys_are_read_from_auth_get() {
        let output = r#"[{"entity":"client.x","key":"QUJD","caps":{}}]"#;
        assert_eq!(parse_key(output).unwrap(), "QUJD");
        assert!(parse_key("[]").is_err());
    }
}
