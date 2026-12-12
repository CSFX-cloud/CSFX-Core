use crate::common::harness;
use api_gateway::audit_forward::forward_pending;
use chrono::Utc;
use entity::entities::audit_log;
use sea_orm::{ActiveModelTrait, ActiveValue::Set};
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::net::TcpListener;
use uuid::Uuid;

async fn collect(listener: TcpListener) -> String {
    let mut received = String::new();
    while let Ok(Ok((mut stream, _))) =
        tokio::time::timeout(Duration::from_secs(2), listener.accept()).await
    {
        stream.read_to_string(&mut received).await.unwrap();
    }
    received
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn audit_records_reach_the_syslog_server_once() {
    let harness = harness().await;
    let message = format!("forwarded-{}", Uuid::new_v4());
    let now = Utc::now().fixed_offset();
    audit_log::ActiveModel {
        id: Set(Uuid::new_v4()),
        service: Set("api-gateway".to_string()),
        level: Set("INFO".to_string()),
        classification: Set("audit".to_string()),
        message: Set(message.clone()),
        created_at: Set(now),
        kind: Set("user".to_string()),
        fields: Set(serde_json::json!({})),
        occurrences: Set(1),
        last_seen_at: Set(now),
        ..Default::default()
    }
    .insert(&harness.db)
    .await
    .unwrap();

    let unreachable = forward_pending(&harness.db, "127.0.0.1:1", Duration::ZERO).await;
    assert!(unreachable.is_err());

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let server = tokio::spawn(collect(listener));
    forward_pending(&harness.db, &address, Duration::ZERO)
        .await
        .unwrap();
    forward_pending(&harness.db, &address, Duration::ZERO)
        .await
        .unwrap();
    assert_eq!(server.await.unwrap().matches(&message).count(), 1);
}
