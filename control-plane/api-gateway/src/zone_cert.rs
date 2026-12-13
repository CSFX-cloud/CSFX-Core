use chrono::{DateTime, Duration, NaiveDate, Utc};
use entity::entities::system_settings;
use sea_orm::{sea_query::OnConflict, ActiveValue, DatabaseConnection, EntityTrait};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use shared::openbao::OpenBao;
use uuid::Uuid;

use crate::{dns_sync, hostname_policy};

const ISSUE_PATH: &str = "csfx-pki-zones/issue/zone";
const VALIDITY: &str = "2160h";
const RENEW_BEFORE_DAYS: i64 = 30;
const PEM_CERTIFICATE_MARKER: &str = "-----BEGIN CERTIFICATE-----";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssuedCertificate {
    pub sans: Vec<String>,
    pub cert_pem: String,
    pub key_pem: String,
    pub expires_on: NaiveDate,
}

fn settings_key(gateway_id: Uuid) -> String {
    format!("ingress.certificate.{gateway_id}")
}

pub struct NameScope<'a> {
    pub zone: &'a str,
    pub excluded: &'a str,
}

impl NameScope<'_> {
    pub fn permits(&self, hostname: &str) -> bool {
        let name = hostname.strip_prefix("*.").unwrap_or(hostname);
        let inside = name == self.zone || dns_sync::in_zone(name, self.zone);
        inside && !hostname_policy::is_platform_name(name, self.excluded)
    }
}

pub fn needs_issue(stored: Option<&IssuedCertificate>, sans: &[String], today: NaiveDate) -> bool {
    match stored {
        Some(cert) => {
            cert.sans != sans
                || cert.expires_on - today < Duration::days(RENEW_BEFORE_DAYS)
                || !is_chained(cert)
        }
        None => true,
    }
}

fn is_chained(cert: &IssuedCertificate) -> bool {
    cert.cert_pem.matches(PEM_CERTIFICATE_MARKER).count() > 1
}

pub fn issue_request(sans: &[String], scope: &NameScope) -> anyhow::Result<Value> {
    if let Some(outside) = sans.iter().find(|san| !scope.permits(san)) {
        anyhow::bail!("{outside} is outside the zone certificate scope");
    }
    let (common_name, alt_names) = sans
        .split_first()
        .ok_or_else(|| anyhow::anyhow!("a zone certificate needs at least one name"))?;
    Ok(json!({
        "common_name": common_name,
        "alt_names": alt_names.join(","),
        "ttl": VALIDITY,
    }))
}

pub async fn issue(
    openbao: &OpenBao,
    sans: &[String],
    scope: &NameScope<'_>,
) -> anyhow::Result<IssuedCertificate> {
    let certificate = openbao
        .pki(ISSUE_PATH, &issue_request(sans, scope)?)
        .await?;
    let expires_on = DateTime::from_timestamp(certificate.expiration, 0)
        .ok_or_else(|| anyhow::anyhow!("invalid certificate expiration"))?
        .date_naive();
    Ok(IssuedCertificate {
        sans: sans.to_vec(),
        cert_pem: certificate.chain_pem(),
        key_pem: certificate
            .private_key_pem
            .ok_or_else(|| anyhow::anyhow!("openbao returned no private key"))?,
        expires_on,
    })
}

pub fn tls_section(cert: &IssuedCertificate) -> Value {
    json!({
        "certificates": [{ "certFile": cert.cert_pem, "keyFile": cert.key_pem }]
    })
}

pub async fn certificate_for(
    db: &DatabaseConnection,
    openbao: Option<&OpenBao>,
    gateway_id: Uuid,
    sans: &[String],
) -> anyhow::Result<Option<IssuedCertificate>> {
    if sans.is_empty() {
        return Ok(None);
    }
    let today = Utc::now().date_naive();
    let stored = load(db, gateway_id).await?;
    if !needs_issue(stored.as_ref(), sans, today) {
        return Ok(stored);
    }
    let Some(openbao) = openbao else {
        tracing::warn!(gateway_id = %gateway_id, "openbao unavailable, keeping the stored gateway certificate");
        return Ok(stored);
    };
    let zone = dns_sync::zone_from_env();
    let excluded = dns_sync::platform_hostname(&zone);
    let scope = NameScope {
        zone: &zone,
        excluded: &excluded,
    };
    let issued = issue(openbao, sans, &scope).await?;
    store(db, gateway_id, &issued).await?;
    tracing::info!(gateway_id = %gateway_id, sans = sans.len(), "gateway certificate issued");
    Ok(Some(issued))
}

async fn load(
    db: &DatabaseConnection,
    gateway_id: Uuid,
) -> anyhow::Result<Option<IssuedCertificate>> {
    let row = system_settings::Entity::find_by_id(settings_key(gateway_id))
        .one(db)
        .await?;
    Ok(row.and_then(|row| serde_json::from_value(row.value).ok()))
}

async fn store(
    db: &DatabaseConnection,
    gateway_id: Uuid,
    cert: &IssuedCertificate,
) -> anyhow::Result<()> {
    let row = system_settings::ActiveModel {
        key: ActiveValue::Set(settings_key(gateway_id)),
        value: ActiveValue::Set(serde_json::to_value(cert)?),
        updated_at: ActiveValue::Set(Utc::now().fixed_offset()),
    };
    system_settings::Entity::insert(row)
        .on_conflict(
            OnConflict::column(system_settings::Column::Key)
                .update_columns([
                    system_settings::Column::Value,
                    system_settings::Column::UpdatedAt,
                ])
                .to_owned(),
        )
        .exec(db)
        .await?;
    Ok(())
}

pub async fn remove(db: &DatabaseConnection, gateway_id: Uuid) -> anyhow::Result<()> {
    system_settings::Entity::delete_by_id(settings_key(gateway_id))
        .exec(db)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 10, 21).unwrap()
    }

    fn scope() -> NameScope<'static> {
        NameScope {
            zone: "csfx.internal",
            excluded: "console.csfx.internal",
        }
    }

    fn sans() -> Vec<String> {
        vec!["web.csfx.internal".to_string()]
    }

    fn stored(expires_on: NaiveDate) -> IssuedCertificate {
        IssuedCertificate {
            sans: sans(),
            cert_pem: format!("{PEM_CERTIFICATE_MARKER}\n{PEM_CERTIFICATE_MARKER}\n"),
            key_pem: "key".to_string(),
            expires_on,
        }
    }

    #[test]
    fn the_scope_admits_only_zone_names_outside_the_console() {
        let scope = scope();
        assert!(scope.permits("web.csfx.internal"));
        assert!(scope.permits("*.apps.csfx.internal"));
        assert!(scope.permits("csfx.internal"));
        assert!(!scope.permits("console.csfx.internal"));
        assert!(!scope.permits("api.console.csfx.internal"));
        assert!(!scope.permits("*.console.csfx.internal"));
        assert!(!scope.permits("evilcsfx.internal"));
        assert!(!scope.permits("example.com"));
    }

    #[test]
    fn issue_requests_name_every_san() {
        let names = vec!["a.csfx.internal".to_string(), "b.csfx.internal".to_string()];
        let request = issue_request(&names, &scope()).unwrap();
        assert_eq!(request["common_name"], "a.csfx.internal");
        assert_eq!(request["alt_names"], "b.csfx.internal");
        assert_eq!(request["ttl"], VALIDITY);
        assert!(issue_request(&[], &scope()).is_err());
        let console = vec!["console.csfx.internal".to_string()];
        assert!(issue_request(&console, &scope()).is_err());
    }

    #[test]
    fn unchained_certificates_are_reissued() {
        let mut issued = stored(today() + Duration::days(90));
        assert!(!needs_issue(Some(&issued), &sans(), today()));
        issued.cert_pem = PEM_CERTIFICATE_MARKER.to_string();
        assert!(needs_issue(Some(&issued), &sans(), today()));
    }

    #[test]
    fn reissue_is_needed_when_missing_changed_or_close_to_expiry() {
        let issued = stored(today() + Duration::days(90));
        assert!(needs_issue(None, &sans(), today()));
        assert!(needs_issue(
            Some(&issued),
            &["other.csfx.internal".to_string()],
            today()
        ));
        let late = today() + Duration::days(90 - RENEW_BEFORE_DAYS + 1);
        assert!(needs_issue(Some(&issued), &sans(), late));
    }

    #[test]
    fn tls_section_inlines_the_pem_pair() {
        let issued = stored(today());
        let section = tls_section(&issued);
        assert_eq!(section["certificates"][0]["certFile"], issued.cert_pem);
        assert_eq!(section["certificates"][0]["keyFile"], issued.key_pem);
    }
}
