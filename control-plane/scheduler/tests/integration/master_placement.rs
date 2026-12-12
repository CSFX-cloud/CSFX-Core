use scheduler::db::workloads;
use shared::master_scheduling::set_masters_schedulable;
use uuid::Uuid;

use crate::common::{
    insert_agent_with_role, placing_exclusive, small_request, unique_name, Placing,
};

async fn assigned_agent(fixture: &Placing, exclude_masters: bool) -> Option<Uuid> {
    let mut request = small_request(&unique_name("masters"));
    request.exclude_masters = exclude_masters;
    let response = fixture.service.schedule(request).await.unwrap();
    workloads::get_by_id(&fixture.db, response.workload_id)
        .await
        .unwrap()
        .unwrap()
        .assigned_agent_id
}

#[tokio::test]
#[ignore = "requires postgres"]
async fn masters_are_skipped_while_master_scheduling_is_off() {
    let fixture = placing_exclusive().await;
    set_masters_schedulable(&fixture.db, false).await.unwrap();
    let master = insert_agent_with_role(&fixture.db, "master").await;

    for _ in 0..5 {
        assert_ne!(assigned_agent(&fixture, false).await, Some(master));
    }
}

#[tokio::test]
#[ignore = "requires postgres"]
async fn excluded_workloads_skip_masters_even_when_master_scheduling_is_on() {
    let fixture = placing_exclusive().await;
    set_masters_schedulable(&fixture.db, true).await.unwrap();
    let master = insert_agent_with_role(&fixture.db, "master").await;

    let mut assigned = Vec::new();
    for _ in 0..5 {
        assigned.push(assigned_agent(&fixture, true).await);
    }
    set_masters_schedulable(&fixture.db, false).await.unwrap();

    assert!(!assigned.contains(&Some(master)));
}
