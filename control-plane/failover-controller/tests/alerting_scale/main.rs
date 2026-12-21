#[allow(dead_code)]
#[path = "../integration/common.rs"]
mod common;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use entity::entities::failover_events;
use failover_controller::services::alerting;
use failover_controller::services::eviction::EvictionService;
use sea_orm::sea_query::Expr;
use sea_orm::{ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter};

use common::{
    database, elected_leader, insert_agent, insert_metric, mock_url, retire_fleet, STALE_LOCK,
};

const SMALL_FLEET: usize = 10;
const LARGE_FLEET: usize = 1000;
const ROUND_BUDGET: Duration = Duration::from_secs(2);

async fn populate(db: &DatabaseConnection, count: usize) {
    for _ in 0..count {
        let agent = insert_agent(db, "Online", Some(0), None).await;
        insert_metric(db, agent.id, (10.0, 10.0, 10.0), 5).await;
    }
}

async fn close_open_events(db: &DatabaseConnection) {
    failover_events::Entity::update_many()
        .col_expr(failover_events::Column::Status, Expr::value("resolved"))
        .filter(failover_events::Column::Status.eq("open"))
        .exec(db)
        .await
        .expect("open events must close");
}

async fn measured_round(db: &mut DatabaseConnection) -> (Vec<String>, Duration) {
    let statements = Arc::new(Mutex::new(Vec::new()));
    let recorder = statements.clone();
    db.set_metric_callback(move |info| {
        recorder.lock().unwrap().push(info.statement.to_string());
    });
    let eviction = EvictionService::new(db.clone());
    let leader = elected_leader().await;
    let started = Instant::now();
    alerting::round(db, &eviction, &leader)
        .await
        .expect("round must succeed");
    let elapsed = started.elapsed();
    let recorded = statements.lock().unwrap().clone();
    (recorded, elapsed)
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL and etcd via ETCD_ENDPOINTS"]
async fn alert_round_query_count_is_independent_of_fleet_size() {
    let _guard = STALE_LOCK.lock().await;
    mock_url();
    let mut db = database().await;
    retire_fleet(&db).await;
    close_open_events(&db).await;
    measured_round(&mut db).await;

    populate(&db, SMALL_FLEET).await;
    let (small_queries, _) = measured_round(&mut db).await;
    populate(&db, LARGE_FLEET - SMALL_FLEET).await;
    let (large_queries, elapsed) = measured_round(&mut db).await;
    retire_fleet(&db).await;

    assert_eq!(
        small_queries.len(),
        large_queries.len(),
        "small={:#?} large={:#?}",
        small_queries,
        large_queries
    );
    assert!(elapsed < ROUND_BUDGET, "round took {:?}", elapsed);
}
