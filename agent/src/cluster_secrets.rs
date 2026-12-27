use anyhow::{anyhow, bail, Context, Result};
use rcgen::{CertificateParams, DnType, KeyPair};
use reqwest::Client;
use serde::Deserialize;
use serde_json::{json, Value};
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;
use tracing::warn;

use crate::client::JoinPlan;
use crate::pki::{client_identity, AgentPki};

const OPENBAO_PORT: u16 = 8200;
const SERVER_NAME: &str = "openbao.csfx.invalid";
const REVOKE_PATH: &str = "v1/auth/token/revoke-self";
const LOGIN_PATH: &str = "v1/auth/approle/login";
const JOIN_ROLE_ID: &str = "csfx-master-join";
const SIGN_PATH: &str = "v1/csfx-pki-services/sign/openbao-server";
const NODE_CERTIFICATE_TTL: &str = "8760h";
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
    pub secret_key: Option<String>,
    #[serde(default)]
    pub site_secret: Option<String>,
    #[serde(default)]
    pub ceph_fsid: Option<String>,
    #[serde(default)]
    pub ceph_mon_secret: Option<String>,
    #[serde(default)]
    pub ceph_admin_secret: Option<String>,
}

pub struct NodeCertificate {
    pub chain_pem: String,
    pub key_pem: String,
}

pub struct JoinMaterial {
    pub secrets: ClusterSecrets,
    pub node_certificate: NodeCertificate,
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

fn client(ca_pem: &str, address: IpAddr) -> Result<Client> {
    Client::builder()
        .timeout(REQUEST_TIMEOUT)
        .tls_backend_preconfigured(client_identity::client_config(ca_pem)?)
        .resolve(SERVER_NAME, SocketAddr::new(address, OPENBAO_PORT))
        .build()
        .context("Failed to build OpenBao client")
}

fn endpoint(path: &str) -> String {
    format!("https://{SERVER_NAME}:{OPENBAO_PORT}/{path}")
}

async fn login(client: &Client, secret_id: &str) -> Result<String> {
    let login: Value = client
        .post(endpoint(LOGIN_PATH))
        .json(&json!({ "role_id": JOIN_ROLE_ID, "secret_id": secret_id }))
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

fn signing_request() -> Result<(String, String)> {
    let key = KeyPair::generate().context("Failed to generate the node key")?;
    let mut params = CertificateParams::default();
    params
        .distinguished_name
        .push(DnType::CommonName, SERVER_NAME);
    let request = params
        .serialize_request(&key)
        .and_then(|request| request.pem())
        .context("Failed to build the node certificate request")?;
    Ok((request, key.serialize_pem()))
}

fn certificate_chain(response: &Value) -> Result<String> {
    let field = |name: &str| {
        response["data"][name]
            .as_str()
            .ok_or_else(|| anyhow!("OpenBao signature carried no {name}"))
    };
    Ok(format!(
        "{}\n{}\n",
        field("certificate")?,
        field("issuing_ca")?
    ))
}

async fn node_certificate(client: &Client, token: &str) -> Result<NodeCertificate> {
    let (request, key_pem) = signing_request()?;
    let response: Value = client
        .post(endpoint(SIGN_PATH))
        .header("X-Vault-Token", token)
        .json(&json!({
            "csr": request,
            "common_name": SERVER_NAME,
            "alt_names": format!("{SERVER_NAME},localhost"),
            "ip_sans": "127.0.0.1",
            "ttl": NODE_CERTIFICATE_TTL,
        }))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(NodeCertificate {
        chain_pem: certificate_chain(&response)?,
        key_pem,
    })
}

async fn join_material(client: &Client, token: &str) -> Result<JoinMaterial> {
    Ok(JoinMaterial {
        secrets: bundle(client, token).await?,
        node_certificate: node_certificate(client, token).await?,
    })
}

async fn authenticate(addresses: &[IpAddr], secret_id: &str) -> Result<(Client, String)> {
    let ca_pem = AgentPki::load_ca_pem()?;
    for attempt in 1..=FETCH_ATTEMPTS {
        for address in addresses {
            let client = client(&ca_pem, *address)?;
            match login(&client, secret_id).await {
                Ok(token) => return Ok((client, token)),
                Err(error) => {
                    warn!(node = %address, attempt, error = %error, "OpenBao refused the join secret")
                }
            }
        }
        if attempt < FETCH_ATTEMPTS {
            tokio::time::sleep(FETCH_RETRY_DELAY).await;
        }
    }
    bail!("no OpenBao node accepted the join secret")
}

pub async fn fetch(plan: &JoinPlan) -> Result<JoinMaterial> {
    let addresses = peer_addresses(&plan.etcd_initial_cluster, &plan.etcd_name);
    if addresses.is_empty() {
        bail!("join plan names no OpenBao node");
    }
    let (client, token) = authenticate(&addresses, &plan.join_secret_id).await?;
    let material = join_material(&client, &token).await;
    revoke(&client, &token).await;
    material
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
            join_secret_id: "secret".into(),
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
    fn node_certificate_request_keeps_the_key_local() {
        let (request, key) = signing_request().unwrap();
        assert!(request.contains("CERTIFICATE REQUEST"));
        assert!(!request.contains("PRIVATE KEY"));
        assert!(key.contains("PRIVATE KEY"));
    }

    #[test]
    fn signed_certificates_carry_their_issuer() {
        let response = json!({"data": {"certificate": "leaf", "issuing_ca": "issuer"}});
        assert_eq!(certificate_chain(&response).unwrap(), "leaf\nissuer\n");
        assert!(certificate_chain(&json!({"data": {"certificate": "leaf"}})).is_err());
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
        assert!(secrets.secret_key.is_none());
        assert_eq!(secrets.registry_role_id, "rr");
    }
}
