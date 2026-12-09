use axum_server::tls_rustls::RustlsConfig;
use rcgen::{CertificateParams, DistinguishedName, DnType, KeyPair, SanType};
use serde_json::json;
use shared::openbao::OpenBao;
use std::{net::IpAddr, sync::Arc, time::Duration};

const ISSUE_PATH: &str = "csfx-pki-services/issue/gateway";
const COMMON_NAME: &str = "csfx-gateway";
const CERTIFICATE_TTL: &str = "720h";
const LOCALHOST: &str = "localhost";
const RETRY_INTERVAL: Duration = Duration::from_secs(30);

struct ServingCertificate {
    cert_pem: String,
    key_pem: String,
    renew_in: Duration,
}

#[derive(Debug, PartialEq, Eq)]
pub struct SubjectNames {
    pub dns: Vec<String>,
    pub ips: Vec<IpAddr>,
}

fn detect_primary_ip() -> Option<IpAddr> {
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("8.8.8.8:80").ok()?;
    Some(socket.local_addr().ok()?.ip())
}

fn append_san(san_hosts: &mut String, san: &str) {
    if san_hosts.split(',').any(|existing| existing.trim() == san) {
        return;
    }
    san_hosts.push(',');
    san_hosts.push_str(san);
}

pub fn split_names(san_hosts: &str) -> SubjectNames {
    let mut names = SubjectNames {
        dns: Vec::new(),
        ips: Vec::new(),
    };
    for san in san_hosts
        .split(',')
        .map(str::trim)
        .filter(|san| !san.is_empty())
    {
        match san.parse::<IpAddr>() {
            Ok(ip) => names.ips.push(ip),
            Err(_) => names.dns.push(san.to_string()),
        }
    }
    names
}

fn subject_names() -> SubjectNames {
    let mut san_hosts =
        std::env::var("TLS_SANS").unwrap_or_else(|_| "localhost,127.0.0.1".to_string());
    if let Some(primary_ip) = detect_primary_ip() {
        append_san(&mut san_hosts, &primary_ip.to_string());
    }
    let zone = crate::dns_sync::zone_from_env();
    append_san(&mut san_hosts, &crate::dns_sync::platform_hostname(&zone));
    split_names(&san_hosts)
}

fn joined<T: ToString>(values: &[T]) -> String {
    values
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

fn renewal_delay(expiration: i64) -> Duration {
    let remaining = expiration - chrono::Utc::now().timestamp();
    Duration::from_secs(u64::try_from(remaining * 2 / 3).unwrap_or(0)).max(RETRY_INTERVAL)
}

pub fn issue_request(names: &SubjectNames) -> serde_json::Value {
    json!({
        "common_name": names.dns.first().map_or(LOCALHOST, String::as_str),
        "alt_names": joined(&names.dns),
        "ip_sans": joined(&names.ips),
        "ttl": CERTIFICATE_TTL,
    })
}

async fn issue(openbao: &OpenBao, names: &SubjectNames) -> anyhow::Result<ServingCertificate> {
    let certificate = openbao.pki(ISSUE_PATH, &issue_request(names)).await?;
    let key_pem = certificate
        .private_key_pem
        .clone()
        .ok_or_else(|| anyhow::anyhow!("openbao returned no private key"))?;
    Ok(ServingCertificate {
        cert_pem: certificate.chain_pem(),
        key_pem,
        renew_in: renewal_delay(certificate.expiration),
    })
}

fn self_signed(names: &SubjectNames) -> anyhow::Result<ServingCertificate> {
    let key_pair = KeyPair::generate()?;
    let mut params = CertificateParams::default();
    params.distinguished_name = DistinguishedName::new();
    params
        .distinguished_name
        .push(DnType::CommonName, COMMON_NAME);
    params.subject_alt_names = names
        .dns
        .iter()
        .map(|name| name.as_str().try_into().map(SanType::DnsName))
        .chain(names.ips.iter().map(|ip| Ok(SanType::IpAddress(*ip))))
        .collect::<Result<_, _>>()?;
    let cert = params.self_signed(&key_pair)?;
    Ok(ServingCertificate {
        cert_pem: cert.pem(),
        key_pem: key_pair.serialize_pem(),
        renew_in: RETRY_INTERVAL,
    })
}

async fn obtain(
    openbao: Option<&OpenBao>,
    names: &SubjectNames,
) -> anyhow::Result<ServingCertificate> {
    let Some(openbao) = openbao else {
        tracing::warn!("openbao client unavailable, serving a self-signed certificate");
        return self_signed(names);
    };
    match issue(openbao, names).await {
        Ok(certificate) => {
            tracing::info!(dns = ?names.dns, ips = ?names.ips, "TLS certificate issued by the services authority");
            Ok(certificate)
        }
        Err(error) => {
            tracing::warn!(error = %error, "TLS certificate issue failed, serving a self-signed certificate");
            self_signed(names)
        }
    }
}

fn restrict_alpn_to_http1(config: &RustlsConfig) {
    let mut inner = (*config.get_inner()).clone();
    inner.alpn_protocols = vec![b"http/1.1".to_vec()];
    config.reload_from_config(Arc::new(inner));
}

async fn install(config: &RustlsConfig, certificate: ServingCertificate) -> anyhow::Result<()> {
    config
        .reload_from_pem(
            certificate.cert_pem.into_bytes(),
            certificate.key_pem.into_bytes(),
        )
        .await?;
    restrict_alpn_to_http1(config);
    Ok(())
}

fn spawn_renewal(
    config: RustlsConfig,
    openbao: Option<OpenBao>,
    names: SubjectNames,
    first: Duration,
) {
    tokio::spawn(async move {
        let mut wait = first;
        loop {
            tokio::time::sleep(wait).await;
            wait = match obtain(openbao.as_ref(), &names).await {
                Ok(certificate) => {
                    let renew_in = certificate.renew_in;
                    match install(&config, certificate).await {
                        Ok(()) => renew_in,
                        Err(error) => {
                            tracing::warn!(error = %error, "TLS certificate reload failed");
                            RETRY_INTERVAL
                        }
                    }
                }
                Err(error) => {
                    tracing::warn!(error = %error, "TLS certificate renewal failed");
                    RETRY_INTERVAL
                }
            };
        }
    });
}

async fn configured_files() -> anyhow::Result<Option<RustlsConfig>> {
    let cert_path = std::env::var("TLS_CERT").unwrap_or_default();
    let key_path = std::env::var("TLS_KEY").unwrap_or_default();
    if cert_path.is_empty() || key_path.is_empty() {
        return Ok(None);
    }
    let config =
        RustlsConfig::from_pem(std::fs::read(&cert_path)?, std::fs::read(&key_path)?).await?;
    restrict_alpn_to_http1(&config);
    tracing::info!(cert = %cert_path, "TLS loaded from files");
    Ok(Some(config))
}

pub async fn serving_config(openbao: Option<OpenBao>) -> anyhow::Result<RustlsConfig> {
    if let Some(config) = configured_files().await? {
        return Ok(config);
    }
    let names = subject_names();
    let initial = obtain(openbao.as_ref(), &names).await?;
    let renew_in = initial.renew_in;
    let config =
        RustlsConfig::from_pem(initial.cert_pem.into_bytes(), initial.key_pem.into_bytes()).await?;
    restrict_alpn_to_http1(&config);
    spawn_renewal(config.clone(), openbao, names, renew_in);
    Ok(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn append_san_adds_a_name_once() {
        let mut hosts = "localhost,127.0.0.1".to_string();
        append_san(&mut hosts, "console.csfx.internal");
        append_san(&mut hosts, "console.csfx.internal");
        append_san(&mut hosts, "localhost");
        assert_eq!(hosts, "localhost,127.0.0.1,console.csfx.internal");
    }

    #[test]
    fn names_are_split_into_dns_and_ip_entries() {
        let names = split_names("localhost, 127.0.0.1,,console.csfx.internal,::1");
        assert_eq!(names.dns, vec!["localhost", "console.csfx.internal"]);
        assert_eq!(joined(&names.ips), "127.0.0.1,::1",);
    }

    #[test]
    fn issue_requests_use_a_name_the_gateway_role_allows() {
        let request = issue_request(&split_names("console.csfx.internal,10.0.0.1"));
        assert_eq!(request["common_name"], "console.csfx.internal");
        assert_eq!(request["ip_sans"], "10.0.0.1");
        let bare = issue_request(&split_names("10.0.0.1"));
        assert_eq!(bare["common_name"], LOCALHOST);
    }

    #[test]
    fn renewal_happens_after_two_thirds_of_the_lifetime() {
        let in_thirty_days = chrono::Utc::now().timestamp() + 30 * 86_400;
        let delay = renewal_delay(in_thirty_days);
        assert!(delay <= Duration::from_secs(20 * 86_400));
        assert!(delay >= Duration::from_secs(20 * 86_400 - 5));
        assert_eq!(renewal_delay(0), RETRY_INTERVAL);
    }

    #[test]
    fn self_signed_fallback_covers_every_name() {
        let names = split_names("localhost,10.0.0.1");
        let certificate = self_signed(&names).unwrap();
        assert!(certificate.cert_pem.contains("BEGIN CERTIFICATE"));
        assert_eq!(certificate.renew_in, RETRY_INTERVAL);
    }
}
