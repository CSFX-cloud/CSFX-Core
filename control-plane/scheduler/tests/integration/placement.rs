use scheduler::db::{pending, workloads};
use scheduler::models::workload::{CreateWorkloadRequest, Named, WorkloadStatus};
use sea_orm::{ActiveModelTrait, EntityTrait};
use serde_json::json;
use uuid::Uuid;

use crate::common::{
    insert_agent, insert_local_volume, insert_resource_group, insert_volume, placing,
    placing_exclusive, request_with_volumes, small_request, unique_name, Placing,
};

fn request_with_ports(name: &str, node_port: u16) -> CreateWorkloadRequest {
    serde_json::from_value(json!({
        "name": name,
        "image": "nginx:latest",
        "cpu_millicores": 10,
        "memory_bytes": 1048576,
        "disk_bytes": 1048576,
        "ports": [{"container_port": 80, "node_port": node_port, "protocol": "tcp"}]
    }))
    .unwrap()
}

#[tokio::test]
#[ignore = "requires postgres"]
async fn schedulable_workloads_are_assigned_and_recorded() {
    let fixture = placing().await;

    let response = fixture
        .service
        .schedule(small_request(&unique_name("placed")))
        .await
        .unwrap();

    assert!(matches!(response.status, WorkloadStatus::Scheduled));
    let agent_id = response.assigned_agent_id.expect("agent must be assigned");
    assert!(response.message.contains(&agent_id.to_string()));
    let stored = workloads::get_by_id(&fixture.db, response.workload_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored.assigned_agent_id, Some(agent_id));
}

#[tokio::test]
#[ignore = "requires postgres"]
async fn requested_node_ports_are_kept_on_placement() {
    let fixture = placing().await;
    let node_port =
        30000 + u16::from_le_bytes(uuid::Uuid::new_v4().as_bytes()[..2].try_into().unwrap()) % 2768;

    let response = fixture
        .service
        .schedule(request_with_ports(&unique_name("ports"), node_port))
        .await
        .unwrap();

    let stored = workloads::get_by_id(&fixture.db, response.workload_id)
        .await
        .unwrap()
        .unwrap();
    let ports = stored.ports.expect("ports must be stored");
    assert_eq!(ports[0]["node_port"].as_u64(), Some(u64::from(node_port)));
}

#[tokio::test]
#[ignore = "requires postgres"]
async fn replicas_are_all_placed() {
    let fixture = placing().await;
    let mut request = small_request(&unique_name("replicated"));
    request.replicas = Some(3);

    let responses = fixture.service.schedule_replicas(request).await.unwrap();

    assert_eq!(responses.len(), 3);
    assert!(responses
        .iter()
        .all(|response| response.assigned_agent_id.is_some()));
}

#[tokio::test]
#[ignore = "requires postgres"]
async fn invalid_requests_never_reach_the_database() {
    let fixture = placing().await;
    let mut request = small_request(&unique_name("invalid"));
    request.cpu_millicores = -1;

    assert!(fixture.service.schedule(request.clone()).await.is_err());
    assert!(fixture.service.schedule_replicas(request).await.is_err());
}

#[tokio::test]
#[ignore = "requires postgres"]
async fn deleting_a_workload_removes_its_placement() {
    let fixture = placing().await;
    let response = fixture
        .service
        .schedule(small_request(&unique_name("doomed")))
        .await
        .unwrap();

    fixture
        .service
        .delete_workload(response.workload_id)
        .await
        .unwrap();

    assert!(workloads::get_by_id(&fixture.db, response.workload_id)
        .await
        .unwrap()
        .is_none());
}

#[tokio::test]
#[ignore = "requires postgres"]
async fn pending_workloads_are_placed_by_the_retry_loop() {
    let fixture = placing_exclusive().await;
    let pending = workloads::create(&fixture.db, &small_request(&unique_name("retry")), None)
        .await
        .unwrap();
    assert!(pending.assigned_agent_id.is_none());

    for _ in 0..5 {
        if fixture.service.retry_pending().await.is_ok() {
            break;
        }
    }

    let stored = workloads::get_by_id(&fixture.db, pending.id)
        .await
        .unwrap()
        .unwrap();
    assert!(stored.assigned_agent_id.is_some());
}

#[tokio::test]
#[ignore = "requires postgres"]
async fn workloads_move_off_a_dead_agent() {
    let fixture = placing().await;
    let first = fixture
        .service
        .schedule(small_request(&unique_name("survivor")))
        .await
        .unwrap();
    let dead_agent = first.assigned_agent_id.unwrap();
    insert_agent(&fixture.db).await;

    let moved = fixture
        .service
        .reschedule_from_agent(dead_agent, &[first.workload_id])
        .await
        .unwrap();

    assert_eq!(moved.len(), 1);
    let target = moved[0]
        .assigned_agent_id
        .expect("a new agent must be chosen");
    assert_ne!(target, dead_agent);
    let stored = workloads::get_by_id(&fixture.db, first.workload_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored.assigned_agent_id, Some(target));
}

#[tokio::test]
#[ignore = "requires postgres"]
async fn rescheduling_an_unknown_workload_fails() {
    let fixture = placing().await;

    let error = fixture
        .service
        .reschedule_from_agent(Uuid::new_v4(), &[Uuid::new_v4()])
        .await
        .unwrap_err();

    assert!(error.contains("not found"));
}

#[tokio::test]
#[ignore = "requires postgres"]
async fn guest_ips_are_assigned_within_the_resource_group() {
    let fixture = placing().await;
    let group = insert_resource_group().await;
    let mut request = small_request(&unique_name("addressed"));
    request.resource_group_id = Some(group);

    let first = fixture.service.schedule(request.clone()).await.unwrap();
    request.name = unique_name("addressed");
    let second = fixture.service.schedule(request).await.unwrap();

    let first = workloads::get_by_id(&fixture.db, first.workload_id)
        .await
        .unwrap()
        .unwrap();
    let second = workloads::get_by_id(&fixture.db, second.workload_id)
        .await
        .unwrap()
        .unwrap();
    assert!(first.guest_ip.is_some());
    assert_ne!(first.guest_ip, second.guest_ip);
}

#[tokio::test]
#[ignore = "requires postgres"]
async fn missing_guest_ips_are_backfilled() {
    let fixture = placing().await;
    let group = insert_resource_group().await;
    let mut request = small_request(&unique_name("legacy"));
    request.resource_group_id = Some(group);
    let legacy = workloads::create(&fixture.db, &request, None)
        .await
        .unwrap();

    let assigned = fixture.service.backfill_guest_ips().await.unwrap();

    assert!(assigned >= 1);
    let stored = workloads::get_by_id(&fixture.db, legacy.id)
        .await
        .unwrap()
        .unwrap();
    assert!(stored.guest_ip.is_some());
}

#[tokio::test]
#[ignore = "requires postgres"]
async fn stacks_are_placed_updated_and_removed() {
    let fixture = placing().await;
    let group = insert_resource_group().await;
    let compose = "services:\n  web:\n    image: nginx:latest\n  cache:\n    image: redis:7\n";

    let created = fixture
        .service
        .schedule_stack(scheduler::models::compose::CreateStackRequest {
            name: unique_name("stack"),
            resource_group_id: group,
            compose_yaml: compose.to_string(),
        })
        .await
        .unwrap();

    assert_eq!(created.workloads.len(), 2);
    assert!(created
        .workloads
        .iter()
        .all(|workload| workload.assigned_agent_id.is_some()));

    fixture.service.stop_stack(created.stack_id).await.unwrap();
    fixture
        .service
        .restart_stack(created.stack_id)
        .await
        .unwrap();
    fixture
        .service
        .redeploy_stack(
            created.stack_id,
            "services:\n  web:\n    image: nginx:1.27\n",
        )
        .await
        .unwrap();
    let members = workloads::get_by_stack_id(&fixture.db, created.stack_id)
        .await
        .unwrap();
    assert!(members.iter().any(|member| member.image == "nginx:1.27"));

    fixture
        .service
        .delete_stack(created.stack_id)
        .await
        .unwrap();
    assert!(workloads::get_by_stack_id(&fixture.db, created.stack_id)
        .await
        .unwrap()
        .is_empty());
}

#[tokio::test]
#[ignore = "requires postgres"]
async fn redeploying_an_unknown_stack_fails() {
    let fixture = placing().await;

    let error = fixture
        .service
        .redeploy_stack(Uuid::new_v4(), "services:\n  web:\n    image: nginx\n")
        .await
        .unwrap_err();

    assert!(error.contains("not found"));
}

async fn volume_state(fixture: &Placing, volume_id: Uuid) -> entity::entities::volumes::Model {
    entity::entities::volumes::Entity::find_by_id(volume_id)
        .one(&fixture.db)
        .await
        .unwrap()
        .unwrap()
}

#[tokio::test]
#[ignore = "requires postgres"]
async fn free_volumes_are_claimed_and_released_with_the_workload() {
    let fixture = placing().await;
    let volume = insert_volume(&fixture.db, None, None).await;

    let response = fixture
        .service
        .schedule(request_with_volumes(&unique_name("mounted"), &[volume]))
        .await
        .unwrap();

    let claimed = volume_state(&fixture, volume).await;
    assert_eq!(claimed.status, "in_use");
    assert_eq!(claimed.attached_to_agent, response.assigned_agent_id);
    assert_eq!(claimed.attached_to_workload, Some(response.workload_id));

    fixture
        .service
        .delete_workload(response.workload_id)
        .await
        .unwrap();
    let released = volume_state(&fixture, volume).await;
    assert_eq!(released.status, "available");
    assert!(released.attached_to_agent.is_none());
}

#[tokio::test]
#[ignore = "requires postgres"]
async fn attached_volumes_pin_the_workload_to_their_agent() {
    let fixture = placing().await;
    let pinned_agent = insert_agent(&fixture.db).await;
    let volume = insert_volume(&fixture.db, Some(pinned_agent), None).await;

    let response = fixture
        .service
        .schedule(request_with_volumes(&unique_name("pinned"), &[volume]))
        .await
        .unwrap();

    assert_eq!(response.assigned_agent_id, Some(pinned_agent));
}

#[tokio::test]
#[ignore = "requires postgres"]
async fn volumes_on_different_agents_conflict() {
    let fixture = placing().await;
    let first = insert_agent(&fixture.db).await;
    let second = insert_agent(&fixture.db).await;
    let volumes = [
        insert_volume(&fixture.db, Some(first), None).await,
        insert_volume(&fixture.db, Some(second), None).await,
    ];

    let error = fixture
        .service
        .schedule(request_with_volumes(&unique_name("split"), &volumes))
        .await
        .unwrap_err();

    assert!(error.contains("conflicting agents"));
}

#[tokio::test]
#[ignore = "requires postgres"]
async fn volumes_held_by_another_workload_leave_the_workload_pending() {
    let fixture = placing().await;
    let agent = insert_agent(&fixture.db).await;
    let holder = workloads::create(&fixture.db, &small_request(&unique_name("holder")), None)
        .await
        .unwrap();
    let volume = insert_volume(&fixture.db, Some(agent), Some(holder.id)).await;

    let response = fixture
        .service
        .schedule(request_with_volumes(&unique_name("blocked"), &[volume]))
        .await
        .unwrap();

    assert!(matches!(response.status, WorkloadStatus::Pending));
    assert!(response.assigned_agent_id.is_none());
    assert_eq!(
        volume_state(&fixture, volume).await.attached_to_workload,
        Some(holder.id)
    );
}

#[tokio::test]
#[ignore = "requires postgres"]
async fn local_volumes_stay_on_the_node_that_first_claimed_them() {
    let fixture = placing().await;
    let home = insert_agent(&fixture.db).await;
    let other = insert_agent(&fixture.db).await;
    let volume = insert_local_volume(&fixture.db).await;

    assert!(shared::volumes::claim(&fixture.db, &[volume], home, None)
        .await
        .unwrap());
    assert_eq!(
        volume_state(&fixture, volume).await.home_agent_id,
        Some(home)
    );
    shared::volumes::release(&fixture.db, volume).await.unwrap();

    let released = volume_state(&fixture, volume).await;
    assert!(released.attached_to_agent.is_none());
    assert_eq!(released.home_agent_id, Some(home));
    assert!(!shared::volumes::claim(&fixture.db, &[volume], other, None)
        .await
        .unwrap());

    let response = fixture
        .service
        .schedule(request_with_volumes(&unique_name("homed"), &[volume]))
        .await
        .unwrap();
    assert_eq!(response.assigned_agent_id, Some(home));
}

#[tokio::test]
#[ignore = "requires postgres"]
async fn shared_volumes_get_no_home_node() {
    let fixture = placing().await;
    let agent = insert_agent(&fixture.db).await;
    let volume = insert_volume(&fixture.db, None, None).await;

    assert!(shared::volumes::claim(&fixture.db, &[volume], agent, None)
        .await
        .unwrap());
    assert!(volume_state(&fixture, volume).await.home_agent_id.is_none());
}

#[tokio::test]
#[ignore = "requires postgres"]
async fn local_volumes_on_an_offline_node_leave_the_workload_pending() {
    let fixture = placing().await;
    let volume = insert_local_volume(&fixture.db).await;
    let gone = Uuid::new_v4();
    entity::entities::volumes::ActiveModel {
        id: sea_orm::Set(volume),
        home_agent_id: sea_orm::Set(Some(gone)),
        ..Default::default()
    }
    .update(&fixture.db)
    .await
    .unwrap();

    let response = fixture
        .service
        .schedule(request_with_volumes(&unique_name("stranded"), &[volume]))
        .await
        .unwrap();

    assert!(matches!(response.status, WorkloadStatus::Pending));
    let stored = workloads::get_by_id(&fixture.db, response.workload_id)
        .await
        .unwrap()
        .unwrap();
    assert!(stored
        .status_reason
        .unwrap_or_default()
        .contains(&format!("its volumes are stored on node {gone}")));
}

fn oversized_request(name: &str) -> CreateWorkloadRequest {
    CreateWorkloadRequest {
        memory_bytes: i64::MAX / 4,
        ..small_request(name)
    }
}

#[tokio::test]
#[ignore = "requires postgres"]
async fn concurrent_assignment_has_exactly_one_winner() {
    let fixture = placing().await;
    let pending = workloads::create(&fixture.db, &small_request(&unique_name("race")), None)
        .await
        .unwrap();
    let mut agents = Vec::new();
    for _ in 0..8 {
        agents.push(insert_agent(&fixture.db).await);
    }

    let attempts: Vec<_> = agents
        .into_iter()
        .map(|agent| {
            let db = fixture.db.clone();
            tokio::spawn(async move { workloads::assign(&db, pending.id, agent, None).await })
        })
        .collect();
    let mut winners = 0;
    for attempt in attempts {
        if attempt.await.unwrap().unwrap() {
            winners += 1;
        }
    }
    assert_eq!(winners, 1);
}

#[tokio::test]
#[ignore = "requires postgres"]
async fn failover_without_capacity_releases_workloads_to_pending() {
    let fixture = placing().await;
    let dead_agent = insert_agent(&fixture.db).await;
    let stranded = workloads::create(
        &fixture.db,
        &oversized_request(&unique_name("stranded")),
        None,
    )
    .await
    .unwrap();
    assert!(
        workloads::assign(&fixture.db, stranded.id, dead_agent, None)
            .await
            .unwrap()
    );

    let responses = fixture
        .service
        .reschedule_from_agent(dead_agent, &[stranded.id])
        .await
        .unwrap();

    assert!(responses[0].assigned_agent_id.is_none());
    let stored = workloads::get_by_id(&fixture.db, stranded.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored.assigned_agent_id, None);
    assert_eq!(stored.status, WorkloadStatus::Pending.name());
}

#[tokio::test]
#[ignore = "requires postgres"]
async fn replacement_placement_avoids_node_port_conflicts() {
    let fixture = placing_exclusive().await;
    let host = insert_agent(&fixture.db).await;
    let node_port =
        30000 + u16::from_le_bytes(Uuid::new_v4().as_bytes()[..2].try_into().unwrap()) % 2768;
    let holder = workloads::create(
        &fixture.db,
        &request_with_ports(&unique_name("holder"), node_port),
        None,
    )
    .await
    .unwrap();
    assert!(workloads::assign(&fixture.db, holder.id, host, None)
        .await
        .unwrap());
    let contender = workloads::create(
        &fixture.db,
        &request_with_ports(&unique_name("contender"), node_port),
        None,
    )
    .await
    .unwrap();

    fixture.service.retry_pending().await.unwrap();

    let stored = workloads::get_by_id(&fixture.db, contender.id)
        .await
        .unwrap()
        .unwrap();
    assert_ne!(stored.assigned_agent_id, Some(host));
}

#[tokio::test]
#[ignore = "requires postgres"]
async fn unplaceable_workloads_back_off() {
    let fixture = placing_exclusive().await;

    let response = fixture
        .service
        .schedule(oversized_request(&unique_name("backoff")))
        .await
        .unwrap();

    let stored = workloads::get_by_id(&fixture.db, response.workload_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored.placement_attempts, 1);
    assert!(stored.next_attempt_at.is_some());
    assert!(stored.status_reason.is_some());
    assert!(pending::get_due(&fixture.db)
        .await
        .unwrap()
        .iter()
        .all(|workload| workload.id != stored.id));
}

#[tokio::test]
#[ignore = "requires postgres"]
async fn placing_a_deferred_workload_resets_its_backoff() {
    let fixture = placing().await;
    let host = insert_agent(&fixture.db).await;
    let workload = workloads::create(&fixture.db, &small_request(&unique_name("reset")), None)
        .await
        .unwrap();
    let unplaced = pending::Unplaced {
        workload_id: workload.id,
        reason: None,
    };
    pending::defer(&fixture.db, &[unplaced]).await.unwrap();

    assert!(workloads::assign(&fixture.db, workload.id, host, None)
        .await
        .unwrap());

    let stored = workloads::get_by_id(&fixture.db, workload.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored.placement_attempts, 0);
    assert!(stored.next_attempt_at.is_none());
}
