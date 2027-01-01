use entity::entities::{dns_records, ingress_routes, site_domains};
use sea_orm::{ColumnTrait, DatabaseConnection, DbErr, EntityTrait, PaginatorTrait, QueryFilter};

use crate::dns_sync;

const INTERNAL_SUFFIX: &str = ".internal";
const INTERNAL_SERVICE_MARKER: &str = ".svc.";

#[derive(Debug)]
pub enum HostnameRejection {
    Reserved,
    Taken,
    Database(DbErr),
}

impl HostnameRejection {
    pub fn message(&self) -> &'static str {
        match self {
            Self::Reserved => "hostname is reserved by the platform",
            Self::Taken => "hostname is already in use",
            Self::Database(_) => "internal error",
        }
    }
}

impl From<DbErr> for HostnameRejection {
    fn from(error: DbErr) -> Self {
        Self::Database(error)
    }
}

pub fn is_reserved(hostname: &str, platform_hostnames: &[impl AsRef<str>]) -> bool {
    is_platform_name(hostname, platform_hostnames) || is_internal_service_name(hostname)
}

pub fn is_platform_name(hostname: &str, platform_hostnames: &[impl AsRef<str>]) -> bool {
    platform_hostnames
        .iter()
        .map(AsRef::as_ref)
        .any(|platform| hostname == platform || dns_sync::in_zone(hostname, platform))
}

fn is_internal_service_name(hostname: &str) -> bool {
    hostname.ends_with(INTERNAL_SUFFIX) && hostname.contains(INTERNAL_SERVICE_MARKER)
}

pub async fn ensure_claimable(
    db: &DatabaseConnection,
    hostname: &str,
) -> Result<(), HostnameRejection> {
    let platform_hostnames = dns_sync::unclaimable_hostnames(&dns_sync::zone_from_env());
    if is_reserved(hostname, &platform_hostnames) {
        return Err(HostnameRejection::Reserved);
    }
    let routes = ingress_routes::Entity::find()
        .filter(ingress_routes::Column::Hostname.eq(hostname))
        .count(db)
        .await?;
    let domains = site_domains::Entity::find()
        .filter(site_domains::Column::Hostname.eq(hostname))
        .count(db)
        .await?;
    let records = dns_records::Entity::find()
        .filter(dns_records::Column::Name.eq(hostname))
        .count(db)
        .await?;
    if routes + domains + records > 0 {
        return Err(HostnameRejection::Taken);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::is_reserved;

    const PLATFORM: &[&str] = &["console.csfx.internal", "s3.csfx.internal"];

    #[test]
    fn platform_hostname_and_everything_below_it_is_reserved() {
        assert!(is_reserved("console.csfx.internal", PLATFORM));
        assert!(is_reserved("api.console.csfx.internal", PLATFORM));
        assert!(is_reserved("a.b.console.csfx.internal", PLATFORM));
        assert!(is_reserved("s3.csfx.internal", PLATFORM));
        assert!(is_reserved("gateway.s3.csfx.internal", PLATFORM));
    }

    #[test]
    fn lookalike_names_are_not_reserved() {
        assert!(!is_reserved("myconsole.csfx.internal", PLATFORM));
        assert!(!is_reserved("console.csfx.internal.example.com", PLATFORM));
        assert!(!is_reserved("app.csfx.internal", PLATFORM));
    }

    #[test]
    fn database_endpoints_are_reserved() {
        let names = crate::dns_sync::unclaimable_hostnames("csfx.internal");
        assert!(is_reserved("orders.group.db.csfx.internal", &names));
        assert!(!is_reserved("mydb.csfx.internal", &names));
    }

    #[test]
    fn internal_service_names_are_reserved() {
        assert!(is_reserved("db.svc.0000.internal", PLATFORM));
        assert!(!is_reserved("svc.example.com", PLATFORM));
    }
}
