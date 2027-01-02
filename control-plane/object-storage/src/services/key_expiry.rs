use anyhow::{bail, Result};
use sea_orm::DatabaseConnection;
use tokio::time::{sleep, Duration};

use crate::{db::access_keys as db, garage::GarageClient, log_error, log_info, log_warn};

const RETRY_INTERVAL: Duration = Duration::from_secs(60);

pub async fn run(db_conn: DatabaseConnection, garage: GarageClient) {
    while let Err(e) = apply_once(&db_conn, &garage).await {
        log_error!(
            "services::key_expiry",
            &format!("access key expiry not applied err={}", e)
        );
        sleep(RETRY_INTERVAL).await;
    }
    log_info!("services::key_expiry", "access key expiry applied");
}

pub async fn apply_once(db_conn: &DatabaseConnection, garage: &GarageClient) -> Result<()> {
    let mut failed = 0;
    for key in db::list_expiring(db_conn).await? {
        let Some(expires_at) = key.expires_at else {
            continue;
        };
        if let Err(e) = garage
            .update_key_expiration(&key.garage_key_id, expires_at.and_utc())
            .await
        {
            failed += 1;
            log_warn!(
                "services::key_expiry",
                &format!("access key not limited id={} err={}", key.id, e)
            );
        }
    }
    if failed > 0 {
        bail!("{} access keys could not be limited", failed);
    }
    Ok(())
}
