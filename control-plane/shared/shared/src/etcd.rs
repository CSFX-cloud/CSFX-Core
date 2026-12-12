use etcd_client::{Certificate, Client, ConnectOptions, Error, Identity, TlsOptions};

pub const ENDPOINTS_VAR: &str = "ETCD_ENDPOINTS";
pub const CA_FILE_VAR: &str = "ETCD_CA_FILE";
pub const CERT_FILE_VAR: &str = "ETCD_CERT_FILE";
pub const KEY_FILE_VAR: &str = "ETCD_KEY_FILE";
pub const DEFAULT_ENDPOINTS: &str = "http://localhost:2379";
pub const WORKER_MANIFEST_PREFIX: &str = "/csfx/config/worker_release_manifest/";
pub const WORKER_MANIFEST_SIGNATURE_PREFIX: &str = "/csfx/config/worker_release_manifest_sig/";

pub fn parse_endpoints(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(str::trim)
        .filter(|endpoint| !endpoint.is_empty())
        .map(str::to_string)
        .collect()
}

pub fn endpoints_from_env() -> Vec<String> {
    let raw = std::env::var(ENDPOINTS_VAR).unwrap_or_else(|_| DEFAULT_ENDPOINTS.to_string());
    let endpoints = parse_endpoints(&raw);
    if endpoints.is_empty() {
        return parse_endpoints(DEFAULT_ENDPOINTS);
    }
    endpoints
}

fn read_pem(variable: &str) -> Result<Vec<u8>, Error> {
    let path = std::env::var(variable)
        .map_err(|_| Error::InvalidArgs(format!("{variable} must be set with {CA_FILE_VAR}")))?;
    Ok(std::fs::read(path)?)
}

fn options_from_env() -> Result<Option<ConnectOptions>, Error> {
    if std::env::var_os(CA_FILE_VAR).is_none() {
        return Ok(None);
    }
    let identity = Identity::from_pem(read_pem(CERT_FILE_VAR)?, read_pem(KEY_FILE_VAR)?);
    let tls = TlsOptions::new()
        .ca_certificate(Certificate::from_pem(read_pem(CA_FILE_VAR)?))
        .identity(identity);
    Ok(Some(ConnectOptions::new().with_tls(tls)))
}

pub async fn connect(endpoints: &[String]) -> Result<Client, Error> {
    Client::connect(endpoints, options_from_env()?).await
}

pub async fn connect_from_env() -> Result<Client, Error> {
    connect(&endpoints_from_env()).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_lists_are_split_and_trimmed() {
        assert_eq!(
            parse_endpoints("http://a:2379, http://b:2379,,"),
            vec!["http://a:2379", "http://b:2379"]
        );
    }

    #[test]
    fn blank_lists_yield_no_endpoints() {
        assert!(parse_endpoints(" , ").is_empty());
    }
}
