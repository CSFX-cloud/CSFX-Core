use base64::{engine::general_purpose::STANDARD, Engine};
use rcgen::{
    BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair,
    KeyUsagePurpose,
};
use serde_json::json;
use time::{Duration, OffsetDateTime};

pub const SERVER_CA: &str = "server-ca";
pub const SERVER_CA_KEY: &str = "server-ca-key";
pub const CLIENT_CA: &str = "client-ca";
pub const CLIENT_CA_KEY: &str = "client-ca-key";

const ADMIN_GROUP: &str = "system:masters";
const AUTHORITY_YEARS: i64 = 10;
const CLOCK_SKEW: Duration = Duration::minutes(5);

pub struct Authority {
    pub certificate_pem: String,
    pub key_pem: String,
}

pub struct AdminAccess {
    pub kubeconfig: String,
    pub expires_at: OffsetDateTime,
}

pub struct KubeconfigRequest<'a> {
    pub server_ca_pem: &'a str,
    pub client_ca_pem: &'a str,
    pub client_ca_key_pem: &'a str,
    pub cluster: &'a str,
    pub server_url: &'a str,
    pub user: &'a str,
    pub lifetime: Duration,
}

pub fn new_authority(common_name: &str) -> Result<Authority, rcgen::Error> {
    let key = KeyPair::generate()?;
    let mut params = CertificateParams::default();
    params
        .distinguished_name
        .push(DnType::CommonName, common_name);
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    params.key_usages = vec![
        KeyUsagePurpose::KeyCertSign,
        KeyUsagePurpose::DigitalSignature,
        KeyUsagePurpose::KeyEncipherment,
    ];
    params.not_before = OffsetDateTime::now_utc() - CLOCK_SKEW;
    params.not_after = params.not_before + Duration::days(365 * AUTHORITY_YEARS);
    Ok(Authority {
        certificate_pem: params.self_signed(&key)?.pem(),
        key_pem: key.serialize_pem(),
    })
}

pub fn admin_kubeconfig(request: &KubeconfigRequest) -> Result<AdminAccess, rcgen::Error> {
    let issuer = Issuer::from_ca_cert_pem(
        request.client_ca_pem,
        KeyPair::from_pem(request.client_ca_key_pem)?,
    )?;
    let key = KeyPair::generate()?;
    let mut params = CertificateParams::default();
    params.distinguished_name = Default::default();
    params
        .distinguished_name
        .push(DnType::OrganizationName, ADMIN_GROUP);
    params
        .distinguished_name
        .push(DnType::CommonName, request.user);
    params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ClientAuth];
    let now = OffsetDateTime::now_utc();
    params.not_before = now - CLOCK_SKEW;
    params.not_after = now + request.lifetime;
    let certificate = params.signed_by(&key, &issuer)?;
    let document = json!({
        "apiVersion": "v1",
        "kind": "Config",
        "current-context": request.cluster,
        "clusters": [{ "name": request.cluster, "cluster": {
            "server": request.server_url,
            "certificate-authority-data": STANDARD.encode(request.server_ca_pem),
        }}],
        "users": [{ "name": request.user, "user": {
            "client-certificate-data": STANDARD.encode(certificate.pem()),
            "client-key-data": STANDARD.encode(key.serialize_pem()),
        }}],
        "contexts": [{ "name": request.cluster, "context": {
            "cluster": request.cluster,
            "user": request.user,
        }}],
    });
    Ok(AdminAccess {
        kubeconfig: format!("{document:#}"),
        expires_at: params.not_after,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kubeconfig_carries_the_server_ca_and_a_short_lived_client_certificate() {
        let server = new_authority("server").unwrap();
        let client = new_authority("client").unwrap();

        let access = admin_kubeconfig(&KubeconfigRequest {
            server_ca_pem: &server.certificate_pem,
            client_ca_pem: &client.certificate_pem,
            client_ca_key_pem: &client.key_pem,
            cluster: "prod",
            server_url: "https://10.0.0.254:6443",
            user: "admin",
            lifetime: Duration::hours(8),
        })
        .unwrap();

        let document: serde_json::Value = serde_json::from_str(&access.kubeconfig).unwrap();
        let cluster = &document["clusters"][0]["cluster"];
        assert_eq!(
            cluster["certificate-authority-data"],
            STANDARD.encode(&server.certificate_pem)
        );
        assert!(document["users"][0]["user"]["client-key-data"].is_string());
        assert!(access.expires_at < OffsetDateTime::now_utc() + Duration::hours(9));
    }
}
