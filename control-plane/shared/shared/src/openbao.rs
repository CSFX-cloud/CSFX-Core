use std::{
    net::{IpAddr, SocketAddr},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use reqwest::{Certificate, Client, Identity, Method, StatusCode};
use serde_json::{json, Value};
use thiserror::Error;
use tokio::sync::RwLock;

const CREDENTIAL_CA: &str = "openbao-ca";
const CREDENTIAL_CLIENT_CERTIFICATE: &str = "openbao-client-certificate";
const CREDENTIAL_CLIENT_KEY: &str = "openbao-client-key";
const CREDENTIAL_ROLE_ID: &str = "openbao-role-id";
const CREDENTIAL_SECRET_ID: &str = "openbao-secret-id";
const CERTIFICATE_ROLE_PREFIX: &str = "csfx-service-";
const ADDRESSES_VARIABLE: &str = "OPENBAO_ADDRS";
const VIP_VARIABLE: &str = "CSFX_VIP_ADDRESS";
const LOCAL_ADDRESS: &str = "https://127.0.0.1:8200";
pub const SERVER_NAME: &str = "openbao.csfx.invalid";
const API_VERSION_PREFIX: &str = "/v1/";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const TOKEN_REFRESH_MARGIN: Duration = Duration::from_secs(60);

#[derive(Debug, Error)]
pub enum OpenBaoError {
    #[error("openbao credential {name} could not be read: {source}")]
    Credential {
        name: &'static str,
        source: std::io::Error,
    },
    #[error("openbao client could not be built: {0}")]
    Client(#[from] reqwest::Error),
    #[error("openbao is not bootstrapped yet")]
    NotBootstrapped,
    #[error("no openbao node is reachable")]
    Unreachable,
    #[error("openbao rejected the request status={status} detail={detail}")]
    Rejected { status: u16, detail: String },
    #[error("openbao response could not be decoded")]
    Decode,
    #[error("openbao address {0} must be a url with an ip address")]
    Address(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PkiCertificate {
    pub certificate_pem: String,
    pub issuing_ca_pem: String,
    pub serial_number: String,
    pub expiration: i64,
    pub private_key_pem: Option<String>,
}

impl PkiCertificate {
    pub fn from_response(response: &Value) -> Result<Self, OpenBaoError> {
        let data = response.get("data").ok_or(OpenBaoError::Decode)?;
        let text = |name: &str| {
            data.get(name)
                .and_then(Value::as_str)
                .map(str::to_string)
                .ok_or(OpenBaoError::Decode)
        };
        Ok(Self {
            certificate_pem: text("certificate")?,
            issuing_ca_pem: text("issuing_ca")?,
            serial_number: text("serial_number")?,
            expiration: data
                .get("expiration")
                .and_then(Value::as_i64)
                .ok_or(OpenBaoError::Decode)?,
            private_key_pem: text("private_key").ok(),
        })
    }

    pub fn chain_pem(&self) -> String {
        format!("{}\n{}\n", self.certificate_pem, self.issuing_ca_pem)
    }
}

struct Session {
    token: String,
    expires_at: Instant,
}

struct Node {
    url: String,
    client: Client,
}

struct Tls {
    ca_pem: String,
    ca: Certificate,
    identity: Identity,
}

enum Login {
    AppRole { role_id: String, secret_id: String },
    Certificate { role: String },
}

struct Inner {
    ca_pem: String,
    nodes: Vec<Node>,
    login: Login,
    session: RwLock<Option<Session>>,
}

struct Call<'a> {
    method: &'a Method,
    path: &'a str,
    body: Option<&'a Value>,
    wrap_ttl: Option<&'a str>,
}

#[derive(Clone)]
pub struct OpenBao {
    inner: Arc<Inner>,
}

pub fn node_addresses(explicit: Option<&str>, vip: Option<&str>) -> Vec<String> {
    if let Some(list) = explicit.filter(|value| !value.trim().is_empty()) {
        return list
            .split(',')
            .map(|address| address.trim().to_string())
            .filter(|address| !address.is_empty())
            .collect();
    }
    let mut nodes = vec![LOCAL_ADDRESS.to_string()];
    if let Some(vip) = vip.filter(|value| !value.is_empty()) {
        nodes.push(format!("https://{vip}:8200"));
    }
    nodes
}

pub fn rejection_detail(body: &Value) -> String {
    body.get("errors")
        .and_then(Value::as_array)
        .map(|errors| {
            errors
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join("; ")
        })
        .unwrap_or_default()
}

fn read_credential(directory: &Path, name: &'static str) -> Result<String, OpenBaoError> {
    std::fs::read_to_string(directory.join(name))
        .map(|value| value.trim().to_string())
        .map_err(|source| OpenBaoError::Credential { name, source })
}

fn required_credential(directory: &Path, name: &'static str) -> Result<String, OpenBaoError> {
    let value = read_credential(directory, name)?;
    if value.is_empty() {
        return Err(OpenBaoError::Credential {
            name,
            source: std::io::Error::new(std::io::ErrorKind::InvalidData, "file is empty"),
        });
    }
    Ok(value)
}

fn optional_credential(
    directory: &Path,
    name: &'static str,
) -> Result<Option<String>, OpenBaoError> {
    match read_credential(directory, name) {
        Ok(value) => Ok(Some(value)),
        Err(OpenBaoError::Credential { source, .. })
            if source.kind() == std::io::ErrorKind::NotFound =>
        {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

fn login_for(directory: &Path) -> Result<Login, OpenBaoError> {
    let role_id = optional_credential(directory, CREDENTIAL_ROLE_ID)?;
    let secret_id = optional_credential(directory, CREDENTIAL_SECRET_ID)?;
    Ok(match (role_id, secret_id) {
        (Some(role_id), Some(secret_id)) => Login::AppRole { role_id, secret_id },
        _ => Login::Certificate {
            role: format!(
                "{CERTIFICATE_ROLE_PREFIX}{}",
                crate::service_identity::service_name()
            ),
        },
    })
}

fn login_request(login: &Login) -> Result<(&'static str, Value), OpenBaoError> {
    match login {
        Login::AppRole { role_id, secret_id } => {
            if role_id.is_empty() || secret_id.is_empty() {
                return Err(OpenBaoError::NotBootstrapped);
            }
            Ok((
                "auth/approle/login",
                json!({ "role_id": role_id, "secret_id": secret_id }),
            ))
        }
        Login::Certificate { role } => Ok(("auth/cert/login", json!({ "name": role }))),
    }
}

fn load_tls(directory: &Path) -> Result<Tls, OpenBaoError> {
    let ca = required_credential(directory, CREDENTIAL_CA)?;
    let mut identity_pem = required_credential(directory, CREDENTIAL_CLIENT_CERTIFICATE)?;
    identity_pem.push('\n');
    identity_pem.push_str(&required_credential(directory, CREDENTIAL_CLIENT_KEY)?);
    Ok(Tls {
        ca: Certificate::from_pem(ca.as_bytes())?,
        ca_pem: ca,
        identity: Identity::from_pem(identity_pem.as_bytes())?,
    })
}

pub fn pinned_target(address: &str) -> Result<(String, SocketAddr), OpenBaoError> {
    let invalid = || OpenBaoError::Address(address.to_string());
    let url = reqwest::Url::parse(address).map_err(|_| invalid())?;
    let ip: IpAddr = url
        .host_str()
        .map(|host| host.trim_start_matches('[').trim_end_matches(']'))
        .and_then(|host| host.parse().ok())
        .ok_or_else(invalid)?;
    let port = url.port_or_known_default().ok_or_else(invalid)?;
    let pinned = format!("{}://{SERVER_NAME}:{port}", url.scheme());
    Ok((pinned, SocketAddr::new(ip, port)))
}

fn node(tls: &Tls, address: &str) -> Result<Node, OpenBaoError> {
    let (url, target) = pinned_target(address)?;
    let client = Client::builder()
        .timeout(REQUEST_TIMEOUT)
        .tls_certs_only([tls.ca.clone()])
        .identity(tls.identity.clone())
        .resolve(SERVER_NAME, target)
        .build()?;
    Ok(Node { url, client })
}

impl OpenBao {
    pub fn from_environment() -> Result<Self, OpenBaoError> {
        let directory = std::env::var("CREDENTIALS_DIRECTORY")
            .map(PathBuf::from)
            .map_err(|_| OpenBaoError::Credential {
                name: CREDENTIAL_CA,
                source: std::io::Error::from(std::io::ErrorKind::NotFound),
            })?;
        let tls = load_tls(&directory)?;
        let nodes = node_addresses(
            std::env::var(ADDRESSES_VARIABLE).ok().as_deref(),
            std::env::var(VIP_VARIABLE).ok().as_deref(),
        )
        .iter()
        .map(|address| node(&tls, address))
        .collect::<Result<_, _>>()?;
        Ok(Self {
            inner: Arc::new(Inner {
                ca_pem: tls.ca_pem,
                nodes,
                login: login_for(&directory)?,
                session: RwLock::new(None),
            }),
        })
    }

    pub fn root_ca_pem(&self) -> &str {
        &self.inner.ca_pem
    }

    pub async fn request(
        &self,
        method: Method,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Option<Value>, OpenBaoError> {
        self.authorized(Call {
            method: &method,
            path,
            body,
            wrap_ttl: None,
        })
        .await
    }

    pub async fn request_wrapped(
        &self,
        method: Method,
        path: &str,
        wrap_ttl: &str,
    ) -> Result<Option<Value>, OpenBaoError> {
        self.authorized(Call {
            method: &method,
            path,
            body: None,
            wrap_ttl: Some(wrap_ttl),
        })
        .await
    }

    pub async fn pki(&self, path: &str, body: &Value) -> Result<PkiCertificate, OpenBaoError> {
        let response = self
            .request(Method::POST, path, Some(body))
            .await?
            .ok_or(OpenBaoError::Decode)?;
        PkiCertificate::from_response(&response)
    }

    pub async fn delete_ignoring_missing(&self, path: &str) -> Result<(), OpenBaoError> {
        match self.request(Method::DELETE, path, None).await {
            Ok(_) | Err(OpenBaoError::Rejected { status: 404, .. }) => Ok(()),
            Err(error) => Err(error),
        }
    }

    pub async fn is_available(&self) -> bool {
        let call = Call {
            method: &Method::GET,
            path: "sys/health",
            body: None,
            wrap_ttl: None,
        };
        self.send(&call, None).await.is_ok()
    }

    async fn authorized(&self, call: Call<'_>) -> Result<Option<Value>, OpenBaoError> {
        let token = self.token().await?;
        match self.send(&call, Some(&token)).await {
            Err(OpenBaoError::Rejected { status: 403, .. }) => {
                *self.inner.session.write().await = None;
                let token = self.token().await?;
                self.send(&call, Some(&token)).await
            }
            outcome => outcome,
        }
    }

    async fn token(&self) -> Result<String, OpenBaoError> {
        if let Some(session) = self.inner.session.read().await.as_ref() {
            if session.expires_at > Instant::now() + TOKEN_REFRESH_MARGIN {
                return Ok(session.token.clone());
            }
        }
        self.login().await
    }

    async fn login(&self) -> Result<String, OpenBaoError> {
        let (path, credentials) = login_request(&self.inner.login)?;
        let call = Call {
            method: &Method::POST,
            path,
            body: Some(&credentials),
            wrap_ttl: None,
        };
        let response = self.send(&call, None).await?.ok_or(OpenBaoError::Decode)?;
        let auth = response.get("auth").ok_or(OpenBaoError::Decode)?;
        let token = auth
            .get("client_token")
            .and_then(Value::as_str)
            .ok_or(OpenBaoError::Decode)?
            .to_string();
        let lease = auth
            .get("lease_duration")
            .and_then(Value::as_u64)
            .ok_or(OpenBaoError::Decode)?;
        *self.inner.session.write().await = Some(Session {
            token: token.clone(),
            expires_at: Instant::now() + Duration::from_secs(lease),
        });
        Ok(token)
    }

    async fn send(
        &self,
        call: &Call<'_>,
        token: Option<&str>,
    ) -> Result<Option<Value>, OpenBaoError> {
        let mut last_failure = OpenBaoError::Unreachable;
        for node in &self.inner.nodes {
            match self.send_to(node, call, token).await {
                Err(OpenBaoError::Unreachable) => {
                    tracing::warn!(node = %node.url, path = %call.path, "openbao node unreachable");
                    last_failure = OpenBaoError::Unreachable;
                }
                outcome => return outcome,
            }
        }
        Err(last_failure)
    }

    async fn send_to(
        &self,
        node: &Node,
        call: &Call<'_>,
        token: Option<&str>,
    ) -> Result<Option<Value>, OpenBaoError> {
        let url = format!("{}{API_VERSION_PREFIX}{}", node.url, call.path);
        let mut request = node.client.request(call.method.clone(), url);
        if let Some(token) = token {
            request = request.header("X-Vault-Token", token);
        }
        if let Some(wrap_ttl) = call.wrap_ttl {
            request = request.header("X-Vault-Wrap-TTL", wrap_ttl);
        }
        if let Some(body) = call.body {
            request = request.json(body);
        }
        let response = request.send().await.map_err(|error| {
            tracing::warn!(node = %node.url, error = %error, "openbao request failed");
            OpenBaoError::Unreachable
        })?;
        interpret(response).await
    }
}

async fn interpret(response: reqwest::Response) -> Result<Option<Value>, OpenBaoError> {
    let status = response.status();
    if status == StatusCode::NO_CONTENT {
        return Ok(None);
    }
    if status.is_server_error() {
        return Err(OpenBaoError::Unreachable);
    }
    let body: Value = response.json().await.unwrap_or(Value::Null);
    if status.is_success() {
        return Ok(Some(body));
    }
    Err(OpenBaoError::Rejected {
        status: status.as_u16(),
        detail: rejection_detail(&body),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_credential_names_the_file() {
        let directory =
            std::env::temp_dir().join(format!("csfx-openbao-empty-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(directory.join(CREDENTIAL_CA), "\n").unwrap();
        let error = required_credential(&directory, CREDENTIAL_CA).unwrap_err();
        std::fs::remove_dir_all(&directory).unwrap();
        assert!(error.to_string().contains("openbao-ca"));
        assert!(error.to_string().contains("empty"));
    }

    #[test]
    fn explicit_addresses_are_split_and_trimmed() {
        let nodes = node_addresses(Some("https://a:8200, https://b:8200,"), Some("10.0.0.9"));
        assert_eq!(nodes, vec!["https://a:8200", "https://b:8200"]);
    }

    #[test]
    fn default_addresses_use_the_local_node_then_the_vip() {
        assert_eq!(
            node_addresses(None, Some("10.0.0.9")),
            vec!["https://127.0.0.1:8200", "https://10.0.0.9:8200"]
        );
        assert_eq!(
            node_addresses(Some("  "), None),
            vec!["https://127.0.0.1:8200"]
        );
    }

    #[test]
    fn nodes_are_reached_by_ip_but_verified_by_name() {
        let (url, target) = pinned_target("https://10.100.0.4:8200").unwrap();
        assert_eq!(url, "https://openbao.csfx.invalid:8200");
        assert_eq!(target, "10.100.0.4:8200".parse().unwrap());
        let (plain, _) = pinned_target("http://127.0.0.1:4000").unwrap();
        assert_eq!(plain, "http://openbao.csfx.invalid:4000");
        assert!(pinned_target("https://vault.example:8200").is_err());
        assert!(pinned_target("not a url").is_err());
    }

    #[test]
    fn pki_responses_are_decoded() {
        let response = json!({"data": {
            "certificate": "leaf", "issuing_ca": "issuer", "serial_number": "0a",
            "expiration": 1_900_000_000, "private_key": "key",
        }});
        let certificate = PkiCertificate::from_response(&response).unwrap();
        assert_eq!(certificate.chain_pem(), "leaf\nissuer\n");
        assert_eq!(certificate.private_key_pem.as_deref(), Some("key"));
        assert_eq!(certificate.expiration, 1_900_000_000);
        let signed = json!({"data": {
            "certificate": "leaf", "issuing_ca": "issuer", "serial_number": "0a",
            "expiration": 1,
        }});
        assert!(PkiCertificate::from_response(&signed)
            .unwrap()
            .private_key_pem
            .is_none());
        assert!(PkiCertificate::from_response(&json!({"data": {}})).is_err());
    }

    #[test]
    fn logins_use_approle_credentials_or_the_service_certificate() {
        let directory = std::env::temp_dir().join(format!("openbao-login-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let certificate = login_for(&directory).unwrap();
        let (path, body) = login_request(&certificate).unwrap();
        assert_eq!(path, "auth/cert/login");
        assert!(body["name"]
            .as_str()
            .unwrap()
            .starts_with(CERTIFICATE_ROLE_PREFIX));

        std::fs::write(directory.join(CREDENTIAL_ROLE_ID), "role\n").unwrap();
        std::fs::write(directory.join(CREDENTIAL_SECRET_ID), "").unwrap();
        let approle = login_for(&directory).unwrap();
        assert!(matches!(
            login_request(&approle),
            Err(OpenBaoError::NotBootstrapped)
        ));
        std::fs::write(directory.join(CREDENTIAL_SECRET_ID), "secret").unwrap();
        let (path, body) = login_request(&login_for(&directory).unwrap()).unwrap();
        assert_eq!(path, "auth/approle/login");
        assert_eq!(body["role_id"], "role");
        std::fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn rejection_detail_joins_error_messages() {
        let body = json!({ "errors": ["permission denied", "invalid token"] });
        assert_eq!(rejection_detail(&body), "permission denied; invalid token");
        assert_eq!(rejection_detail(&Value::Null), "");
    }
}
