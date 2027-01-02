use std::collections::HashSet;

use anyhow::Result;

use super::node_keys::request;

pub async fn fence(address: &str) -> Result<()> {
    request(format!("host-fence {address}")).await.map(drop)
}

pub async fn lift(address: &str) -> Result<()> {
    request(format!("host-unfence {address}")).await.map(drop)
}

pub async fn fenced() -> Result<HashSet<String>> {
    let addresses = request("host-fences".to_string()).await?;
    Ok(addresses.lines().map(str::to_string).collect())
}
