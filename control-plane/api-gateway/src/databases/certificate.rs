use rcgen::{CertificateParams, DnType, ExtendedKeyUsagePurpose, Issuer, KeyPair, KeyUsagePurpose};
use time::{Duration, OffsetDateTime};

use crate::kubernetes::pki::{new_authority, Authority};

const LIFETIME: Duration = Duration::days(3649);
const CLOCK_SKEW: Duration = Duration::minutes(5);

pub struct NodeIdentity {
    pub authority_pem: String,
    pub certificate_pem: String,
    pub key_pem: String,
}

fn sign(authority: &Authority, hosts: &[String]) -> anyhow::Result<NodeIdentity> {
    let issuer = Issuer::from_ca_cert_pem(
        &authority.certificate_pem,
        KeyPair::from_pem(&authority.key_pem)?,
    )?;
    let key = KeyPair::generate()?;
    let names = std::iter::once("localhost".to_string()).chain(hosts.iter().cloned());
    let mut params = CertificateParams::new(names.collect::<Vec<_>>())?;
    params.use_authority_key_identifier_extension = true;
    params.distinguished_name = Default::default();
    params
        .distinguished_name
        .push(DnType::CommonName, "csfx-database");
    params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    params.extended_key_usages = vec![
        ExtendedKeyUsagePurpose::ServerAuth,
        ExtendedKeyUsagePurpose::ClientAuth,
    ];
    let now = OffsetDateTime::now_utc();
    params.not_before = now - CLOCK_SKEW;
    params.not_after = now + LIFETIME;
    Ok(NodeIdentity {
        authority_pem: authority.certificate_pem.clone(),
        certificate_pem: params.signed_by(&key, &issuer)?.pem(),
        key_pem: key.serialize_pem(),
    })
}

pub fn issue(name: &str, hosts: &[String]) -> anyhow::Result<NodeIdentity> {
    sign(&new_authority(&format!("{name}-ca"))?, hosts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use x509_parser::extensions::ParsedExtension;
    use x509_parser::pem::parse_x509_pem;

    #[test]
    fn node_certificates_pass_strict_verification() {
        let identity = issue("orders", &["orders-0.db.internal".to_string()]).unwrap();
        let (_, pem) = parse_x509_pem(identity.certificate_pem.as_bytes()).unwrap();
        let certificate = pem.parse_x509().unwrap();
        let has = |wanted: fn(&ParsedExtension) -> bool| {
            certificate
                .extensions()
                .iter()
                .any(|extension| wanted(extension.parsed_extension()))
        };
        assert!(has(|e| matches!(
            e,
            ParsedExtension::AuthorityKeyIdentifier(_)
        )));
        assert!(has(|e| matches!(
            e,
            ParsedExtension::SubjectAlternativeName(_)
        )));
    }
}
