use entity::entities::{agent_metrics, agents};
use scheduler::db::agents::get_schedulable_agents;
use sea_orm::{ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, QueryFilter};
use uuid::Uuid;

use crate::common::{insert_agent, placing, Placing};

async fn insert_metric(fixture: &Placing, agent_id: Uuid, age_minutes: i64, cpu_cores: i32) {
    agent_metrics::ActiveModel {
        id: Set(Uuid::new_v4()),
        agent_id: Set(agent_id),
        timestamp: Set(chrono::Utc::now().naive_utc() - chrono::Duration::minutes(age_minutes)),
        cpu_cores: Set(Some(cpu_cores)),
        ..Default::default()
    }
    .insert(&fixture.db)
    .await
    .expect("agent metrics must be inserted");
}

async fn delete_metrics(fixture: &Placing, agent_id: Uuid) {
    agent_metrics::Entity::delete_many()
        .filter(agent_metrics::Column::AgentId.eq(agent_id))
        .exec(&fixture.db)
        .await
        .expect("agent metrics must be deleted");
}

async fn allocatable_cpu(fixture: &Placing, agent_id: Uuid) -> Option<i32> {
    get_schedulable_agents(&fixture.db)
        .await
        .unwrap()
        .into_iter()
        .find(|agent| agent.agent_id == agent_id)
        .map(|agent| agent.allocatable_cpu_millicores)
}

#[tokio::test]
#[ignore = "requires postgres"]
async fn capacity_comes_from_the_latest_metric() {
    let fixture = placing().await;
    let agent_id = insert_agent(&fixture.db).await;
    delete_metrics(&fixture, agent_id).await;
    insert_metric(&fixture, agent_id, 10, 2).await;
    insert_metric(&fixture, agent_id, 1, 10).await;
    insert_metric(&fixture, agent_id, 5, 4).await;

    assert_eq!(allocatable_cpu(&fixture, agent_id).await, Some(9000));
}

#[tokio::test]
#[ignore = "requires postgres"]
async fn agents_without_metrics_are_not_schedulable() {
    let fixture = placing().await;
    let agent_id = insert_agent(&fixture.db).await;
    delete_metrics(&fixture, agent_id).await;

    assert_eq!(allocatable_cpu(&fixture, agent_id).await, None);
}

#[tokio::test]
#[ignore = "requires postgres"]
async fn cordoned_and_offline_agents_are_not_schedulable() {
    let fixture = placing().await;
    let cordoned = insert_agent(&fixture.db).await;
    let offline = insert_agent(&fixture.db).await;
    for (id, status, is_cordoned) in [(cordoned, "Online", true), (offline, "Offline", false)] {
        agents::ActiveModel {
            id: Set(id),
            status: Set(status.to_string()),
            cordoned: Set(is_cordoned),
            ..Default::default()
        }
        .update(&fixture.db)
        .await
        .expect("agent must be updated");
    }

    assert_eq!(allocatable_cpu(&fixture, cordoned).await, None);
    assert_eq!(allocatable_cpu(&fixture, offline).await, None);
}
