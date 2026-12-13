use anyhow::{anyhow, bail, Context, Result};
use reqwest::{Certificate, Client, Identity};
use serde::Deserialize;
use serde_json::{json, Value};
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;
use tracing::warn;

use crate::client::JoinPlan;
use crate::pki::AgentPki;

const OPENBAO_PORT: u16 = 8200;
const SERVER_NAME: &str = "openbao.csfx.invalid";
const REVOKE_PATH: &str = "v1/auth/token/revoke-self";
const LOGIN_PATH: &str = "v1/auth/cert/login";
const LOGIN_ROLE: &str = "csfx-master-join";
const BUNDLE_PATH: &str = "v1/csfx-cluster/data/bundle";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const FETCH_ATTEMPTS: u32 = 4;
const FETCH_RETRY_DELAY: Duration = Duration::from_secs(10);

#[derive(Debug, Deserialize)]
pub struct ClusterSecrets {
    pub jwt_secret: String,
    pub garage_admin_token: String,
    pub object_storage_encryption_key: String,
    pub db_password: String,
    pub garage_rpc_secret: String,
    pub patroni_superuser_password: String,
    pub patroni_replication_password: String,
    pub openbao_seal_key: String,
    pub gateway_role_id: String,
    pub gateway_secret_id: String,
    pub registry_role_id: String,
    pub registry_secret_id: String,
    #[serde(default)]
    pub site_secret: Option<String>,
    #[serde(default)]
    pub internal_token: Option<String>,
}

fn peer_addresses(initial_cluster: &str, own_name: &str) -> Vec<IpAddr> {
    let mut addresses: Vec<IpAddr> = initial_cluster
        .split(',')
        .filter_map(|entry| entry.split_once('='))
        .filter(|(name, _)| *name != own_name)
        .filter_map(|(_, url)| url.split_once("://"))
        .filter_map(|(_, address)| address.rsplit_once(':'))
        .filter_map(|(host, _)| host.parse().ok())
        .collect();
    addresses.dedup();
    addresses
}

pub fn openbao_nodes(plan: &JoinPlan) -> Vec<String> {
    peer_addresses(&plan.etcd_initial_cluster, &plan.etcd_name)
        .into_iter()
        .map(|address| format!("https://{address}:{OPENBAO_PORT}"))
        .collect()
}

fn client(ca: &Certificate, identity: &Identity, address: IpAddr) -> Result<Client> {
    Client::builder()
        .timeout(REQUEST_TIMEOUT)
        .tls_certs_only([ca.clone()])
        .identity(identity.clone())
        .resolve(SERVER_NAME, SocketAddr::new(address, OPENBAO_PORT))
        .build()
        .context("Failed to build OpenBao client")
}

fn endpoint(path: &str) -> String {
    format!("https://{SERVER_NAME}:{OPENBAO_PORT}/{path}")
}

async fn login(client: &Client) -> Result<String> {
    let login: Value = client
        .post(endpoint(LOGIN_PATH))
        .json(&json!({ "name": LOGIN_ROLE }))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    login["auth"]["client_token"]
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| anyhow!("OpenBao login returned no token"))
}

async fn bundle(client: &Client, token: &str) -> Result<ClusterSecrets> {
    let mut bundle: Value = client
        .get(endpoint(BUNDLE_PATH))
        .header("X-Vault-Token", token)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    serde_json::from_value(bundle["data"]["data"].take()).context("Malformed cluster bundle")
}

async fn revoke(client: &Client, token: &str) {
    let revoked = client
        .post(endpoint(REVOKE_PATH))
        .header("X-Vault-Token", token)
        .send()
        .await
        .and_then(|response| response.error_for_status());
    if let Err(error) = revoked {
        warn!(error = %error, "OpenBao login token could not be revoked");
    }
}

async fn read_bundle(client: &Client) -> Result<ClusterSecrets> {
    let token = login(client).await?;
    let secrets = bundle(client, &token).await;
    revoke(client, &token).await;
    secrets
}

pub async fn fetch(plan: &JoinPlan) -> Result<ClusterSecrets> {
    let addresses = peer_addresses(&plan.etcd_initial_cluster, &plan.etcd_name);
    if addresses.is_empty() {
        bail!("join plan names no OpenBao node");
    }
    let ca =
        Certificate::from_pem(AgentPki::load_ca_pem()?.as_bytes()).context("Invalid cluster CA")?;
    let identity_pem = format!(
        "{}\n{}",
        AgentPki::load_cert_pem()?,
        AgentPki::load_key_pem()?
    );
    let identity = Identity::from_pem(identity_pem.as_bytes()).context("Invalid agent identity")?;
    for attempt in 1..=FETCH_ATTEMPTS {
        for address in &addresses {
            match read_bundle(&client(&ca, &identity, *address)?).await {
                Ok(secrets) => return Ok(secrets),
                Err(error) => {
                    warn!(node = %address, attempt, error = %error, "OpenBao refused the cluster bundle")
                }
            }
        }
        if attempt < FETCH_ATTEMPTS {
            tokio::time::sleep(FETCH_RETRY_DELAY).await;
        }
    }
    bail!("no OpenBao node released the cluster bundle")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan() -> JoinPlan {
        JoinPlan {
            etcd_name: "node-b".into(),
            etcd_initial_cluster:
                "node-a=https://10.100.0.1:2380,node-b=https://10.100.0.2:2380,node-c=http://10.100.0.3:2380"
                    .into(),
            vip: None,
        }
    }

    #[test]
    fn openbao_nodes_are_the_other_masters() {
        assert_eq!(
            openbao_nodes(&plan()),
            vec!["https://10.100.0.1:8200", "https://10.100.0.3:8200"]
        );
    }

    #[test]
    fn malformed_cluster_entries_are_skipped() {
        assert_eq!(
            peer_addresses(
                "broken,a=nourl,b=https://10.0.0.1:2380,c=https://host:2380",
                "x"
            ),
            vec!["10.0.0.1".parse::<IpAddr>().unwrap()]
        );
    }

    #[test]
    fn bundles_without_optional_secrets_are_accepted() {
        let bundle = json!({
            "jwt_secret": "j", "garage_admin_token": "g", "object_storage_encryption_key": "o",
            "db_password": "d", "garage_rpc_secret": "r", "patroni_superuser_password": "s",
            "patroni_replication_password": "p", "openbao_seal_key": "k",
            "gateway_role_id": "gr", "gateway_secret_id": "gs",
            "registry_role_id": "rr", "registry_secret_id": "rs"
        });
        let secrets: ClusterSecrets = serde_json::from_value(bundle).unwrap();
        assert!(secrets.site_secret.is_none());
        assert_eq!(secrets.registry_role_id, "rr");
    }
}
