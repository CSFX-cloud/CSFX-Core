use anyhow::{anyhow, bail, Context, Result};
use axum::http::HeaderMap;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use csfx_agent_api::ssh_trust::SshTrust;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use webpki::{EndEntityCert, KeyUsage};

use crate::pki::AgentPki;

pub const TICKET_HEADER: &str = "X-Csfx-Proxy-Ticket";
pub const SIGNER_NAME: &str = "signer.tickets.csfx.invalid";
pub const TICKETS_CA_NAME: &str = "CSFX Tickets CA";

pub struct TicketTrust {
    root: CertificateDer<'static>,
}

struct TicketClaims {
    agent_id: String,
    workload_id: String,
    expires_at: i64,
}

struct RawTicket {
    payload: Vec<u8>,
    signature: Vec<u8>,
    chain: Vec<CertificateDer<'static>>,
}

fn decode(part: &str, name: &str) -> Result<Vec<u8>> {
    URL_SAFE_NO_PAD
        .decode(part)
        .with_context(|| format!("invalid ticket {name} encoding"))
}

fn certificates(pem: &[u8]) -> Result<Vec<CertificateDer<'static>>> {
    rustls_pemfile::certs(&mut &*pem)
        .collect::<Result<Vec<_>, _>>()
        .context("invalid ticket certificate chain")
}

fn ticket_header(headers: &HeaderMap) -> Result<&str> {
    headers
        .get(TICKET_HEADER)
        .and_then(|value| value.to_str().ok())
        .ok_or_else(|| anyhow!("missing {} header", TICKET_HEADER))
}

fn read_ticket(raw: &str) -> Result<RawTicket> {
    let mut parts = raw.split('.');
    let (Some(payload), Some(signature), Some(chain), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        bail!("malformed ticket");
    };
    Ok(RawTicket {
        payload: decode(payload, "payload")?,
        signature: decode(signature, "signature")?,
        chain: certificates(&decode(chain, "chain")?)?,
    })
}

fn issued_by_tickets_ca(leaf: &CertificateDer<'_>) -> Result<()> {
    let (_, certificate) =
        x509_parser::parse_x509_certificate(leaf).context("invalid ticket signer certificate")?;
    let issuer = certificate
        .issuer()
        .iter_common_name()
        .next()
        .and_then(|name| name.as_str().ok());
    if issuer != Some(TICKETS_CA_NAME) {
        bail!("ticket signer was not issued by the tickets authority");
    }
    Ok(())
}

impl TicketTrust {
    pub fn load() -> Result<Self> {
        let pem = AgentPki::load_ca_pem().context("failed to load trusted CA certificate")?;
        Self::from_pem(&pem)
    }

    pub fn from_pem(pem: &str) -> Result<Self> {
        let root = certificates(pem.as_bytes())?
            .into_iter()
            .next()
            .ok_or_else(|| anyhow!("trusted CA file holds no certificate"))?;
        Ok(Self { root })
    }

    fn verify_chain(
        &self,
        signer: &EndEntityCert<'_>,
        intermediates: &[CertificateDer<'_>],
    ) -> Result<()> {
        let anchor = webpki::anchor_from_trusted_cert(&self.root)
            .map_err(|e| anyhow!("unusable trust anchor: {e:?}"))?;
        signer
            .verify_for_usage(
                webpki::ALL_VERIFICATION_ALGS,
                &[anchor],
                intermediates,
                UnixTime::now(),
                KeyUsage::client_auth(),
                None,
                None,
            )
            .map_err(|e| anyhow!("ticket signer chain rejected: {e:?}"))?;
        let name = ServerName::try_from(SIGNER_NAME).expect("static signer name");
        signer
            .verify_is_valid_for_subject_name(&name)
            .map_err(|e| anyhow!("ticket signer name rejected: {e:?}"))
    }

    fn verify_signer(&self, ticket: &RawTicket) -> Result<()> {
        let (leaf, intermediates) = ticket
            .chain
            .split_first()
            .ok_or_else(|| anyhow!("ticket carries no signer certificate"))?;
        let signer = EndEntityCert::try_from(leaf)
            .map_err(|e| anyhow!("invalid ticket signer certificate: {e:?}"))?;
        self.verify_chain(&signer, intermediates)?;
        issued_by_tickets_ca(leaf)?;
        signer
            .verify_signature(
                webpki::ring::ECDSA_P256_SHA256,
                &ticket.payload,
                &ticket.signature,
            )
            .map_err(|_| anyhow!("ticket signature verification failed"))
    }

    fn verified_payload(&self, raw: &str) -> Result<Vec<u8>> {
        let ticket = read_ticket(raw)?;
        self.verify_signer(&ticket)?;
        Ok(ticket.payload)
    }

    pub fn verify_ssh_trust(&self, raw: &str) -> Result<SshTrust> {
        let payload = self.verified_payload(raw)?;
        std::str::from_utf8(&payload)
            .ok()
            .and_then(SshTrust::parse)
            .context("ticket does not carry ssh trust")
    }

    pub fn verify(&self, headers: &HeaderMap, scope: &str, expected_agent_id: &str) -> Result<()> {
        let claims = parse_claims(&self.verified_payload(ticket_header(headers)?)?)?;
        if claims.workload_id != scope {
            bail!("proxy ticket workload_id mismatch");
        }
        if claims.agent_id != expected_agent_id {
            bail!("proxy ticket agent_id mismatch");
        }
        if claims.expires_at < chrono::Utc::now().timestamp() {
            bail!("proxy ticket expired");
        }
        Ok(())
    }
}

fn parse_claims(payload_bytes: &[u8]) -> Result<TicketClaims> {
    let payload = std::str::from_utf8(payload_bytes).context("proxy ticket payload not utf8")?;
    let mut parts = payload.splitn(3, '.');
    let agent_id = parts
        .next()
        .ok_or_else(|| anyhow!("proxy ticket missing agent_id"))?
        .to_string();
    let workload_id = parts
        .next()
        .ok_or_else(|| anyhow!("proxy ticket missing workload_id"))?
        .to_string();
    let expires_at = parts
        .next()
        .ok_or_else(|| anyhow!("proxy ticket missing expiry"))?
        .parse::<i64>()
        .context("proxy ticket expiry not a valid timestamp")?;
    Ok(TicketClaims {
        agent_id,
        workload_id,
        expires_at,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rcgen::{
        BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, Issuer,
        KeyPair, SigningKey,
    };

    struct Authority {
        root_pem: String,
        root: Issuer<'static, KeyPair>,
    }

    fn ca_params(name: &str) -> CertificateParams {
        let mut params = CertificateParams::default();
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        params.distinguished_name.push(DnType::CommonName, name);
        params
    }

    fn authority() -> Authority {
        let key = KeyPair::generate().unwrap();
        let params = ca_params("CSFX Root CA");
        let root_pem = params.self_signed(&key).unwrap().pem();
        Authority {
            root_pem,
            root: Issuer::new(params, key),
        }
    }

    struct Signer {
        key: KeyPair,
        chain: String,
    }

    fn signer(authority: &Authority, ca_name: &str, name: &str) -> Signer {
        let ca_key = KeyPair::generate().unwrap();
        let params = ca_params(ca_name);
        let intermediate = params.signed_by(&ca_key, &authority.root).unwrap();
        let intermediate_issuer = Issuer::new(params, ca_key);
        let key = KeyPair::generate().unwrap();
        let mut leaf = CertificateParams::new(vec![name.to_string()]).unwrap();
        leaf.extended_key_usages = vec![ExtendedKeyUsagePurpose::ClientAuth];
        let leaf = leaf.signed_by(&key, &intermediate_issuer).unwrap();
        Signer {
            key,
            chain: format!("{}{}", leaf.pem(), intermediate.pem()),
        }
    }

    fn raw_ticket(signer: &Signer, payload: &str) -> String {
        let signature = signer.key.sign(payload.as_bytes()).unwrap();
        format!(
            "{}.{}.{}",
            URL_SAFE_NO_PAD.encode(payload),
            URL_SAFE_NO_PAD.encode(signature),
            URL_SAFE_NO_PAD.encode(&signer.chain)
        )
    }

    fn ticket_headers(signer: &Signer, payload: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(TICKET_HEADER, raw_ticket(signer, payload).parse().unwrap());
        headers
    }

    fn payload(agent: &str, scope: &str, offset: i64) -> String {
        format!(
            "{agent}.{scope}.{}",
            chrono::Utc::now().timestamp() + offset
        )
    }

    #[test]
    fn a_ticket_from_the_tickets_authority_is_accepted() {
        let authority = authority();
        let trust = TicketTrust::from_pem(&authority.root_pem).unwrap();
        let signer = signer(&authority, TICKETS_CA_NAME, SIGNER_NAME);
        let headers = ticket_headers(&signer, &payload("agent", "w", 60));
        trust.verify(&headers, "w", "agent").unwrap();
        assert!(trust.verify(&headers, "other", "agent").is_err());
        assert!(trust.verify(&headers, "w", "other").is_err());
        let expired = ticket_headers(&signer, &payload("agent", "w", -5));
        assert!(trust.verify(&expired, "w", "agent").is_err());
    }

    #[test]
    fn signers_from_other_authorities_or_names_are_rejected() {
        let authority = authority();
        let trust = TicketTrust::from_pem(&authority.root_pem).unwrap();
        let services = signer(&authority, "CSFX Services CA", SIGNER_NAME);
        let renamed = signer(&authority, TICKETS_CA_NAME, "gateway.csfx.invalid");
        let foreign = signer(&self::authority(), TICKETS_CA_NAME, SIGNER_NAME);
        for candidate in [services, renamed, foreign] {
            let headers = ticket_headers(&candidate, &payload("agent", "w", 60));
            assert!(trust.verify(&headers, "w", "agent").is_err());
        }
    }

    #[test]
    fn a_signature_by_another_key_is_rejected() {
        let authority = authority();
        let trust = TicketTrust::from_pem(&authority.root_pem).unwrap();
        let genuine = signer(&authority, TICKETS_CA_NAME, SIGNER_NAME);
        let forged = Signer {
            key: KeyPair::generate().unwrap(),
            chain: genuine.chain.clone(),
        };
        let headers = ticket_headers(&forged, &payload("agent", "w", 60));
        assert!(trust.verify(&headers, "w", "agent").is_err());
    }

    #[test]
    fn ssh_trust_is_accepted_only_from_the_tickets_authority() {
        let authority = authority();
        let trust = TicketTrust::from_pem(&authority.root_pem).unwrap();
        let ssh_trust = SshTrust {
            agent_id: uuid::Uuid::from_u128(7),
            issued_at: 1_800_000_000,
            user_ca: "ssh-ed25519 AAAA".to_string(),
        };
        let genuine = signer(&authority, TICKETS_CA_NAME, SIGNER_NAME);
        let ticket = raw_ticket(&genuine, &ssh_trust.to_string());
        assert_eq!(trust.verify_ssh_trust(&ticket).unwrap(), ssh_trust);

        let foreign = signer(&self::authority(), TICKETS_CA_NAME, SIGNER_NAME);
        let agent = signer(&authority, "CSFX Agents CA", SIGNER_NAME);
        for forger in [foreign, agent] {
            let forged = raw_ticket(&forger, &ssh_trust.to_string());
            assert!(trust.verify_ssh_trust(&forged).is_err());
        }
        let proxy_ticket = raw_ticket(&genuine, &payload("agent", "w", 60));
        assert!(trust.verify_ssh_trust(&proxy_ticket).is_err());
    }

    #[test]
    fn tickets_without_a_valid_shape_are_rejected() {
        let trust = TicketTrust::from_pem(&authority().root_pem).unwrap();
        let mut headers = HeaderMap::new();
        assert!(trust.verify(&headers, "w", "a").is_err());
        for raw in ["nodot", "!!!.???.***", "YQ.Yg", "YQ.Yg.Yw", "YQ.Yg.Yw.ZA"] {
            headers.insert(TICKET_HEADER, raw.parse().unwrap());
            assert!(trust.verify(&headers, "w", "a").is_err(), "{raw}");
        }
        assert!(TicketTrust::from_pem("not pem").is_err());
    }

    #[test]
    fn claims_are_parsed_from_the_payload() {
        let claims = parse_claims(b"agent.workload.123").unwrap();
        assert_eq!(claims.agent_id, "agent");
        assert_eq!(claims.workload_id, "workload");
        assert_eq!(claims.expires_at, 123);
        assert!(parse_claims(b"agent").is_err());
        assert!(parse_claims(b"agent.workload").is_err());
        assert!(parse_claims(b"agent.workload.soon").is_err());
        assert!(parse_claims(&[0xff, 0xfe]).is_err());
    }
}
