use chrono::{SecondsFormat, Utc};
use sea_orm::{ConnectionTrait, DbBackend, DbConn, DbErr, Statement};
use shared::leader::LeaderLease;
use shared::settings_store;
use std::time::Duration;
use tokio::io::{AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::{interval, sleep, timeout, MissedTickBehavior};

const ADDRESS_VARIABLE: &str = "CSFX_AUDIT_SYSLOG_ADDR";
const LEADER_KEY: &str = "/csfx/leaders/audit-forward";
const SOURCES: [&str; 2] = ["audit_log", "vault_audit"];
const FORWARD_INTERVAL: Duration = Duration::from_secs(5);
const CONNECT_RETRY: Duration = Duration::from_secs(10);
const SEND_TIMEOUT: Duration = Duration::from_secs(10);
const SETTLE: Duration = Duration::from_secs(5);
const BATCH_ROWS: usize = 500;
const PRIORITY_LOG_AUDIT_INFO: u8 = 110;

#[derive(Debug, thiserror::Error)]
pub enum ForwardError {
    #[error("database query failed: {0}")]
    Database(#[from] DbErr),
    #[error("syslog delivery failed: {0}")]
    Delivery(#[from] std::io::Error),
    #[error("syslog delivery timed out")]
    Timeout(#[from] tokio::time::error::Elapsed),
}

struct Record {
    seq: i64,
    body: String,
}

fn frame(source: &str, body: &str) -> String {
    let timestamp = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
    let message =
        format!("<{PRIORITY_LOG_AUDIT_INFO}>1 {timestamp} - csfx-audit - {source} - {body}");
    format!("{} {message}", message.len())
}

fn cursor_key(source: &str) -> String {
    format!("audit.syslog_cursor.{source}")
}

async fn pending(
    db: &DbConn,
    source: &str,
    after: i64,
    settle: Duration,
) -> Result<Vec<Record>, DbErr> {
    let sql = format!(
        "SELECT seq, (to_jsonb(t) - 'seq' - 'recorded_at')::text AS body FROM {source} t \
         WHERE seq > $1 AND recorded_at <= now() - make_interval(secs => $2) \
         ORDER BY seq LIMIT {BATCH_ROWS}"
    );
    let values = [after.into(), settle.as_secs_f64().into()];
    let statement = Statement::from_sql_and_values(DbBackend::Postgres, sql, values);
    db.query_all(statement)
        .await?
        .iter()
        .map(|row| {
            Ok(Record {
                seq: row.try_get("", "seq")?,
                body: row.try_get("", "body")?,
            })
        })
        .collect()
}

async fn send(
    writer: &mut (impl AsyncWrite + Unpin),
    source: &str,
    records: &[Record],
) -> std::io::Result<()> {
    for record in records {
        writer
            .write_all(frame(source, &record.body).as_bytes())
            .await?;
    }
    writer.flush().await
}

async fn forward_source(
    db: &DbConn,
    address: &str,
    source: &str,
    settle: Duration,
) -> Result<usize, ForwardError> {
    let key = cursor_key(source);
    let after = settings_store::read(db, &key)
        .await?
        .and_then(|value| value.as_i64())
        .unwrap_or(0);
    let records = pending(db, source, after, settle).await?;
    let Some(last) = records.last() else {
        return Ok(0);
    };
    let mut stream = timeout(SEND_TIMEOUT, TcpStream::connect(address)).await??;
    timeout(SEND_TIMEOUT, send(&mut stream, source, &records)).await??;
    stream.shutdown().await?;
    settings_store::write(db, &key, last.seq.into()).await?;
    Ok(records.len())
}

pub async fn forward_pending(
    db: &DbConn,
    address: &str,
    settle: Duration,
) -> Result<(), ForwardError> {
    for source in SOURCES {
        while forward_source(db, address, source, settle).await? == BATCH_ROWS {}
    }
    Ok(())
}

async fn connect_with_retry() -> LeaderLease {
    loop {
        match LeaderLease::connect(LEADER_KEY).await {
            Ok(leader) => return leader,
            Err(error) => {
                tracing::warn!(error = %error, "audit forwarding waiting for etcd");
                sleep(CONNECT_RETRY).await;
            }
        }
    }
}

async fn run(db: DbConn, address: String) {
    let leader = connect_with_retry().await;
    let mut tick = interval(FORWARD_INTERVAL);
    tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        tick.tick().await;
        if !leader.is_leader() {
            continue;
        }
        if let Err(error) = forward_pending(&db, &address, SETTLE).await {
            tracing::error!(error = %error, address = %address, "audit forwarding failed");
        }
    }
}

pub fn spawn(db: DbConn) {
    let Some(address) = std::env::var(ADDRESS_VARIABLE)
        .ok()
        .filter(|address| !address.is_empty())
    else {
        return;
    };
    tokio::spawn(run(db, address));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_carry_their_own_length() {
        let framed = frame("audit_log", "{\"message\":\"login\"}");
        let (length, message) = framed.split_once(' ').unwrap();
        assert_eq!(length.parse::<usize>().unwrap(), message.len());
        assert!(message.starts_with("<110>1 "));
        assert!(message.ends_with("csfx-audit - audit_log - {\"message\":\"login\"}"));
    }
}
