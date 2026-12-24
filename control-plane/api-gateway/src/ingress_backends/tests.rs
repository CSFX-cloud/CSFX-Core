use super::*;
use chrono::NaiveDateTime;
use serde_json::json;

fn workload(id: u128, agent: u128, status: &str) -> workloads::Model {
    serde_json::from_value(json!({
        "id": Uuid::from_u128(id),
        "name": "web",
        "image": "nginx",
        "cpu_millicores": 1,
        "memory_bytes": 1,
        "disk_bytes": 1,
        "status": status,
        "assigned_agent_id": Uuid::from_u128(agent),
        "resource_group_id": Uuid::from_u128(1),
        "spread_key": "web",
        "ports": [{ "container_port": 80, "node_port": 30001 }],
        "auto_resources": false,
        "exclude_masters": false,
        "topology_spread": "hard",
        "restart_policy": "always",
        "restart_count": 0,
        "runtime_class": "firecracker",
        "desired_state": "running",
        "restart_requested": false,
        "placement_attempts": 0,
        "site_id": "default",
        "zone": "a",
        "generation": 0,
        "observed_generation": 0,
        "created_at": NaiveDateTime::default(),
    }))
    .unwrap()
}

fn agent(id: u128) -> (Uuid, agents::Model) {
    let model = serde_json::from_value(json!({
        "id": Uuid::from_u128(id),
        "name": "node",
        "hostname": "node",
        "os_type": "linux",
        "os_version": "1",
        "architecture": "x86_64",
        "agent_version": "1",
        "status": "Online",
        "wg_tunnel_ip": format!("10.100.0.{id}"),
        "cordoned": false,
        "kvm_capable": true,
        "role": "worker",
        "cpu_overcommit_ratio": 1.0,
        "memory_overcommit_ratio": 1.0,
        "disk_overcommit_ratio": 1.0,
        "site_id": "default",
        "zone": "a",
        "registered_at": NaiveDateTime::default(),
    }))
    .unwrap();
    (Uuid::from_u128(id), model)
}

fn route() -> ingress_routes::Model {
    ingress_routes::Model {
        id: Uuid::from_u128(9),
        resource_group_id: Uuid::from_u128(1),
        workload_id: Some(Uuid::from_u128(1)),
        function_id: None,
        gateway_id: None,
        hostname: "web.example.com".into(),
        container_port: 80,
        tls: false,
        auth_required: false,
        created_at: NaiveDateTime::default(),
    }
}

#[test]
fn node_port_is_looked_up_by_container_port() {
    let ports = json!([
        { "container_port": 80, "protocol": "tcp", "node_port": 30001 },
        { "container_port": 5432, "node_port": null },
    ]);
    assert_eq!(node_port_for(&ports, 80), Some(30001));
    assert_eq!(node_port_for(&ports, 5432), None);
    assert_eq!(node_port_for(&json!(null), 80), None);
}

#[test]
fn every_running_replica_on_an_online_node_is_a_backend() {
    let candidates = [
        workload(1, 1, "running"),
        workload(2, 2, "running"),
        workload(3, 3, "running"),
        workload(4, 4, "running"),
        workload(5, 1, "failed"),
    ];
    let online = HashMap::from([agent(1), agent(2), agent(3)]);

    let target = resolve_target(route(), &candidates, &online).unwrap();

    assert_eq!(
        target.backends,
        [
            "http://10.100.0.1:30001",
            "http://10.100.0.2:30001",
            "http://10.100.0.3:30001"
        ]
    );
}

#[test]
fn a_dead_primary_leaves_the_route_on_its_replicas() {
    let candidates = [workload(1, 1, "failed"), workload(2, 2, "running")];
    let online = HashMap::from([agent(1), agent(2)]);

    let target = resolve_target(route(), &candidates, &online).unwrap();

    assert_eq!(target.backends, ["http://10.100.0.2:30001"]);
}

#[test]
fn a_route_without_any_healthy_backend_is_dropped() {
    let candidates = [workload(1, 1, "running")];

    assert!(resolve_target(route(), &candidates, &HashMap::new()).is_none());
}
