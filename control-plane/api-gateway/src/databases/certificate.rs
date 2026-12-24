use rcgen::{
    CertificateParams, DnType, ExtendedKeyUsagePurpose, Issuer, KeyPair, KeyUsagePurpose, SanType,
};
use std::net::Ipv4Addr;
use time::{Duration, OffsetDateTime};

use crate::kubernetes::pki::{new_authority, Authority};

const LIFETIME: Duration = Duration::days(3649);
const CLOCK_SKEW: Duration = Duration::minutes(5);

pub struct NodeIdentity {
    pub authority_pem: String,
    pub certificate_pem: String,
    pub key_pem: String,
}

fn sign(authority: &Authority, hosts: &[String], vip: Ipv4Addr) -> anyhow::Result<NodeIdentity> {
    let issuer = Issuer::from_ca_cert_pem(
        &authority.certificate_pem,
        KeyPair::from_pem(&authority.key_pem)?,
    )?;
    let key = KeyPair::generate()?;
    let mut params = CertificateParams::new(hosts.to_vec())?;
    params
        .subject_alt_names
        .push(SanType::IpAddress(vip.into()));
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

pub fn issue(name: &str, hosts: &[String], vip: Ipv4Addr) -> anyhow::Result<NodeIdentity> {
    sign(&new_authority(&format!("{name}-ca"))?, hosts, vip)
}
