use std::collections::{HashMap, HashSet};
use uuid::Uuid;

use crate::models::workload::{AgentResources, TopologySpread};
use shared::bootstrap_tokens::ROLE_MASTER;

const BYTES_PER_MIB: i64 = 1024 * 1024;
const SPREAD_PENALTY: f64 = 30.0;
const PREFERRED_BONUS: f64 = 10.0;
const BALANCE_WEIGHT: f64 = 0.5;
const ZONE_PENALTY: f64 = 40.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Strategy {
    Spread,
    Binpack,
}

impl Strategy {
    pub fn from_name(name: &str) -> Self {
        match name {
            "binpack" => Strategy::Binpack,
            _ => Strategy::Spread,
        }
    }
}

pub struct Demand<'a> {
    pub cpu_millicores: i32,
    pub memory_bytes: i64,
    pub disk_bytes: i64,
    pub spread_key: Option<&'a str>,
    pub topology_spread: TopologySpread,
    pub preferred_agents: Option<&'a HashSet<Uuid>>,
    pub workload_id: Uuid,
    pub replaces: Option<Uuid>,
    pub node_ports: Vec<u16>,
    pub architecture: Option<&'a str>,
    pub exclude_masters: bool,
    pub pinned_agent: Option<Uuid>,
}

struct Candidate<'a> {
    agent: &'a AgentResources,
    colocated: u32,
    zone_replicas: u32,
}

pub fn pick(demand: &Demand, agents: &[AgentResources], strategy: Strategy) -> Option<Uuid> {
    let colocated: Vec<u32> = agents
        .iter()
        .map(|agent| colocated_replicas(demand, agent))
        .collect();
    let replicas_by_zone = replicas_by_zone(agents, &colocated);
    let candidates: Vec<Candidate> = agents
        .iter()
        .zip(colocated)
        .filter(|(agent, _)| fits(demand, agent))
        .map(|(agent, colocated)| Candidate {
            agent,
            colocated,
            zone_replicas: replicas_by_zone
                .get(agent.zone.as_str())
                .copied()
                .unwrap_or(0),
        })
        .collect();
    let lightest_zone = candidates
        .iter()
        .map(|candidate| candidate.zone_replicas)
        .min()
        .unwrap_or(0);
    candidates
        .into_iter()
        .filter(|candidate| {
            demand.topology_spread != TopologySpread::Hard
                || candidate.zone_replicas == lightest_zone
        })
        .map(|candidate| {
            (
                candidate.agent.agent_id,
                score(demand, &candidate, strategy),
            )
        })
        .max_by(|left, right| left.1.total_cmp(&right.1))
        .map(|(agent_id, _)| agent_id)
}

pub fn unplaceable_reason(demand: &Demand, agents: &[AgentResources]) -> String {
    if agents.is_empty() {
        return "No node is online and reporting metrics".to_string();
    }
    let total = agents.len();
    let count =
        |lacking: &dyn Fn(&AgentResources) -> bool| agents.iter().filter(|a| lacking(a)).count();
    let causes = [
        (
            count(&|a| a.free_cpu_millicores < demand.cpu_millicores),
            format!("not enough free CPU (needs {}m)", demand.cpu_millicores),
        ),
        (
            count(&|a| a.free_memory_bytes < demand.memory_bytes),
            format!(
                "not enough free memory (needs {} MiB)",
                demand.memory_bytes / BYTES_PER_MIB
            ),
        ),
        (
            count(&|a| a.free_disk_bytes < demand.disk_bytes),
            format!(
                "not enough free disk (needs {} MiB)",
                demand.disk_bytes / BYTES_PER_MIB
            ),
        ),
        (count(&|a| !a.kvm_capable), "no KVM support".to_string()),
        (
            count(&|a| !architecture_matches(demand, a)),
            format!(
                "architecture is not {}",
                demand.architecture.unwrap_or_default()
            ),
        ),
        (
            count(&|a| !node_ports_free(demand, a)),
            "a requested node port is already in use".to_string(),
        ),
        (
            count(&|a| !pin_allows(demand, a)),
            format!(
                "its volumes are stored on node {}",
                demand.pinned_agent.unwrap_or_default()
            ),
        ),
    ];
    let reasons: Vec<String> = causes
        .into_iter()
        .filter(|(nodes, _)| *nodes > 0)
        .map(|(nodes, cause)| format!("{nodes}/{total} nodes: {cause}"))
        .collect();
    if reasons.is_empty() {
        return "No node fits, spread constraints leave no eligible node".to_string();
    }
    format!("No node fits. {}", reasons.join("; "))
}

fn colocated_replicas(demand: &Demand, agent: &AgentResources) -> u32 {
    demand
        .spread_key
        .and_then(|key| agent.spread_counts.get(key))
        .copied()
        .unwrap_or(0)
}

fn replicas_by_zone<'a>(agents: &'a [AgentResources], colocated: &[u32]) -> HashMap<&'a str, u32> {
    let mut replicas = HashMap::new();
    for (agent, count) in agents
        .iter()
        .zip(colocated)
        .filter(|(_, count)| **count > 0)
    {
        *replicas.entry(agent.zone.as_str()).or_default() += count;
    }
    replicas
}

pub fn commit(agents: &mut [AgentResources], agent_id: Uuid, demand: &Demand) {
    let Some(agent) = agents.iter_mut().find(|agent| agent.agent_id == agent_id) else {
        return;
    };
    agent.free_cpu_millicores -= demand.cpu_millicores;
    agent.free_memory_bytes -= demand.memory_bytes;
    agent.free_disk_bytes -= demand.disk_bytes;
    agent.used_node_ports.extend(
        demand
            .node_ports
            .iter()
            .map(|port| (*port, demand.workload_id)),
    );
    if let Some(key) = demand.spread_key {
        *agent.spread_counts.entry(key.to_string()).or_default() += 1;
    }
}

fn fits(demand: &Demand, agent: &AgentResources) -> bool {
    agent.free_cpu_millicores >= demand.cpu_millicores
        && agent.free_memory_bytes >= demand.memory_bytes
        && agent.free_disk_bytes >= demand.disk_bytes
        && agent.kvm_capable
        && master_allowed(demand, agent)
        && architecture_matches(demand, agent)
        && node_ports_free(demand, agent)
        && pin_allows(demand, agent)
}

fn pin_allows(demand: &Demand, agent: &AgentResources) -> bool {
    demand
        .pinned_agent
        .is_none_or(|pinned| pinned == agent.agent_id)
}

fn master_allowed(demand: &Demand, agent: &AgentResources) -> bool {
    !agent.tainted && !(demand.exclude_masters && agent.role == ROLE_MASTER)
}

fn architecture_matches(demand: &Demand, agent: &AgentResources) -> bool {
    demand
        .architecture
        .is_none_or(|architecture| architecture == agent.architecture)
}

fn node_ports_free(demand: &Demand, agent: &AgentResources) -> bool {
    demand.node_ports.iter().all(|port| {
        agent
            .used_node_ports
            .get(port)
            .is_none_or(|holder| Some(*holder) == demand.replaces || *holder == demand.workload_id)
    })
}

fn utilization(allocatable: f64, free_after: f64) -> f64 {
    if allocatable <= 0.0 {
        return 1.0;
    }
    1.0 - free_after / allocatable
}

fn score(demand: &Demand, candidate: &Candidate, strategy: Strategy) -> f64 {
    let agent = candidate.agent;
    let cpu = utilization(
        agent.allocatable_cpu_millicores as f64,
        (agent.free_cpu_millicores - demand.cpu_millicores) as f64,
    );
    let memory = utilization(
        agent.allocatable_memory_bytes as f64,
        (agent.free_memory_bytes - demand.memory_bytes) as f64,
    );
    let mean = (cpu + memory) / 2.0;
    let packing = match strategy {
        Strategy::Spread => 1.0 - mean,
        Strategy::Binpack => mean,
    } * 100.0;
    let balance = (1.0 - (cpu - memory).abs()) * 100.0;
    let preferred = demand
        .preferred_agents
        .is_some_and(|agents| agents.contains(&agent.agent_id));

    let zone_penalty = if demand.topology_spread == TopologySpread::Soft {
        candidate.zone_replicas as f64 * ZONE_PENALTY
    } else {
        0.0
    };

    packing * (1.0 - BALANCE_WEIGHT) + balance * BALANCE_WEIGHT
        - candidate.colocated as f64 * SPREAD_PENALTY
        - zone_penalty
        + if preferred { PREFERRED_BONUS } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::bootstrap_tokens::ROLE_WORKER;

    const GIB: i64 = 1024 * 1024 * 1024;

    fn agent(free_cpu: i32, free_memory_gib: i64, kvm_capable: bool) -> AgentResources {
        AgentResources {
            agent_id: Uuid::new_v4(),
            allocatable_cpu_millicores: 8000,
            allocatable_memory_bytes: 16 * GIB,
            free_cpu_millicores: free_cpu,
            free_memory_bytes: free_memory_gib * GIB,
            free_disk_bytes: 100 * GIB,
            kvm_capable,
            zone: "default".to_string(),
            spread_counts: HashMap::new(),
            used_node_ports: HashMap::new(),
            architecture: "x86_64".to_string(),
            role: ROLE_WORKER.to_string(),
            tainted: false,
        }
    }

    fn demand<'a>(spread_key: Option<&'a str>) -> Demand<'a> {
        Demand {
            cpu_millicores: 1000,
            memory_bytes: GIB,
            disk_bytes: GIB,
            spread_key,
            topology_spread: TopologySpread::None,
            preferred_agents: None,
            workload_id: Uuid::new_v4(),
            replaces: None,
            node_ports: Vec::new(),
            architecture: None,
            exclude_masters: false,
            pinned_agent: None,
        }
    }

    #[test]
    fn vms_only_land_on_agents_with_the_requested_architecture() {
        let x86 = agent(7000, 14, true);
        let arm = AgentResources {
            architecture: "aarch64".to_string(),
            ..agent(7000, 14, true)
        };
        let agents = vec![x86, arm.clone()];
        let wanted = Demand {
            architecture: Some("aarch64"),
            ..demand(None)
        };

        assert_eq!(pick(&wanted, &agents, Strategy::Spread), Some(arm.agent_id));
        let unavailable = Demand {
            architecture: Some("riscv64"),
            ..demand(None)
        };
        assert_eq!(pick(&unavailable, &agents, Strategy::Spread), None);
        assert!(pick(&demand(None), &agents, Strategy::Spread).is_some());
    }

    #[test]
    fn spread_prefers_emptier_agent_and_binpack_the_fuller_one() {
        let agents = vec![agent(2000, 4, true), agent(7000, 14, true)];
        assert_eq!(
            pick(&demand(None), &agents, Strategy::Spread),
            Some(agents[1].agent_id)
        );
        assert_eq!(
            pick(&demand(None), &agents, Strategy::Binpack),
            Some(agents[0].agent_id)
        );
    }

    #[test]
    fn skips_agents_without_capacity_or_kvm() {
        let agents = vec![agent(500, 14, true), agent(7000, 14, false)];
        assert_eq!(pick(&demand(None), &agents, Strategy::Spread), None);
    }

    fn with_port(agent: &mut AgentResources, port: u16) -> Uuid {
        let holder = Uuid::new_v4();
        agent.used_node_ports.insert(port, holder);
        holder
    }

    #[test]
    fn agents_holding_a_requested_node_port_are_excluded() {
        let mut agents = vec![agent(7000, 14, true), agent(2000, 4, true)];
        with_port(&mut agents[0], 30080);
        let demand = Demand {
            node_ports: vec![30080],
            ..demand(None)
        };
        assert_eq!(
            pick(&demand, &agents, Strategy::Spread),
            Some(agents[1].agent_id)
        );
        with_port(&mut agents[1], 30080);
        assert_eq!(pick(&demand, &agents, Strategy::Spread), None);
    }

    #[test]
    fn a_replacement_may_reuse_the_port_of_the_workload_it_replaces() {
        let mut agents = vec![agent(7000, 14, true)];
        let replaced = with_port(&mut agents[0], 30080);
        let demand = Demand {
            node_ports: vec![30080],
            replaces: Some(replaced),
            ..demand(None)
        };
        assert_eq!(
            pick(&demand, &agents, Strategy::Spread),
            Some(agents[0].agent_id)
        );
    }

    #[test]
    fn committed_placements_reserve_their_node_ports() {
        let mut agents = vec![agent(7000, 14, true), agent(7000, 14, true)];
        let demand = Demand {
            node_ports: vec![30080],
            ..demand(None)
        };
        let first = pick(&demand, &agents, Strategy::Spread).unwrap();
        commit(&mut agents, first, &demand);
        let second = Demand {
            node_ports: vec![30080],
            ..self::demand(None)
        };
        assert_ne!(pick(&second, &agents, Strategy::Spread), Some(first));
    }

    #[test]
    fn spread_key_moves_replicas_to_other_agents() {
        let mut agents = vec![agent(7000, 14, true), agent(7000, 14, true)];
        let first = pick(&demand(Some("web")), &agents, Strategy::Spread).unwrap();
        commit(&mut agents, first, &demand(Some("web")));
        let second = pick(&demand(Some("web")), &agents, Strategy::Spread).unwrap();
        assert_ne!(first, second);
    }

    #[test]
    fn preferred_agent_wins_between_equal_agents() {
        let agents = vec![agent(7000, 14, true), agent(7000, 14, true)];
        let preferred: HashSet<Uuid> = [agents[1].agent_id].into_iter().collect();
        let demand = Demand {
            preferred_agents: Some(&preferred),
            ..demand(None)
        };
        assert_eq!(
            pick(&demand, &agents, Strategy::Spread),
            Some(agents[1].agent_id)
        );
    }

    #[test]
    fn spreading_replicas_outweighs_the_resource_group_preference() {
        let mut agents = vec![agent(7000, 14, true), agent(7000, 14, true)];
        let preferred: HashSet<Uuid> = [agents[0].agent_id].into_iter().collect();
        let first = agents[0].agent_id;
        commit(&mut agents, first, &demand(Some("web")));
        let demand = Demand {
            preferred_agents: Some(&preferred),
            ..demand(Some("web"))
        };
        assert_eq!(
            pick(&demand, &agents, Strategy::Spread),
            Some(agents[1].agent_id)
        );
    }

    fn zoned(zone: &str) -> AgentResources {
        AgentResources {
            zone: zone.to_string(),
            ..agent(7000, 14, true)
        }
    }

    fn spread_demand(topology_spread: TopologySpread) -> Demand<'static> {
        Demand {
            topology_spread,
            ..demand(Some("web"))
        }
    }

    #[test]
    fn hard_topology_places_replicas_in_distinct_zones() {
        let mut agents = vec![zoned("a"), zoned("a"), zoned("b")];
        let demand = spread_demand(TopologySpread::Hard);
        let first = agents[0].agent_id;
        commit(&mut agents, first, &demand);
        assert_eq!(
            pick(&demand, &agents, Strategy::Spread),
            Some(agents[2].agent_id)
        );
    }

    #[test]
    fn hard_topology_falls_back_when_no_other_zone_has_capacity() {
        let mut agents = vec![zoned("a"), zoned("a"), zoned("b")];
        agents[2].free_cpu_millicores = 0;
        let demand = spread_demand(TopologySpread::Hard);
        let first = agents[0].agent_id;
        commit(&mut agents, first, &demand);
        assert_eq!(
            pick(&demand, &agents, Strategy::Spread),
            Some(agents[1].agent_id)
        );
    }

    #[test]
    fn soft_topology_prefers_empty_zone_without_excluding_others() {
        let mut agents = vec![zoned("a"), zoned("b")];
        let demand = spread_demand(TopologySpread::Soft);
        let first = agents[0].agent_id;
        commit(&mut agents, first, &demand);
        assert_eq!(
            pick(&demand, &agents, Strategy::Spread),
            Some(agents[1].agent_id)
        );
        agents[1].free_cpu_millicores = 0;
        assert_eq!(pick(&demand, &agents, Strategy::Spread), Some(first));
    }

    #[test]
    fn three_replicas_land_in_three_zones_by_default() {
        let mut agents: Vec<AgentResources> =
            ["a", "a", "a", "b", "c"].into_iter().map(zoned).collect();
        let demand = spread_demand(TopologySpread::default());
        let zones: HashSet<String> = (0..3)
            .map(|_| {
                let picked = pick(&demand, &agents, Strategy::Spread).unwrap();
                commit(&mut agents, picked, &demand);
                let placed = agents.iter().find(|agent| agent.agent_id == picked);
                placed.unwrap().zone.clone()
            })
            .collect();
        assert_eq!(zones.len(), 3);
    }

    #[test]
    fn soft_topology_prefers_the_lighter_zone_over_an_empty_host() {
        let mut agents = vec![zoned("a"), zoned("a"), zoned("a"), zoned("b")];
        let demand = spread_demand(TopologySpread::Soft);
        for index in [0, 1, 3] {
            let holder = agents[index].agent_id;
            commit(&mut agents, holder, &demand);
        }
        for agent in &mut agents {
            agent.free_cpu_millicores = 7000;
            agent.free_memory_bytes = 14 * GIB;
        }
        assert_eq!(
            pick(&demand, &agents, Strategy::Spread),
            Some(agents[3].agent_id)
        );
    }

    #[test]
    fn replicas_on_full_hosts_still_count_towards_their_zone() {
        for topology_spread in [TopologySpread::Soft, TopologySpread::Hard] {
            let mut agents = vec![zoned("a"), zoned("b"), zoned("b")];
            let demand = spread_demand(topology_spread);
            let full = agents[2].agent_id;
            commit(&mut agents, full, &demand);
            agents[2].free_cpu_millicores = 0;
            assert_eq!(
                pick(&demand, &agents, Strategy::Spread),
                Some(agents[0].agent_id)
            );
        }
    }

    #[test]
    fn none_topology_ignores_zones() {
        let mut agents = vec![zoned("a"), zoned("b")];
        agents[1].free_cpu_millicores = 1500;
        let demand = spread_demand(TopologySpread::None);
        assert_eq!(
            pick(&demand, &agents, Strategy::Spread),
            Some(agents[0].agent_id)
        );
    }

    #[test]
    fn unplaceable_reason_names_the_blocking_resource() {
        let demand = demand(None);
        assert_eq!(
            unplaceable_reason(&demand, &[]),
            "No node is online and reporting metrics"
        );
        let agents = vec![agent(500, 8, true), agent(500, 8, false)];
        let reason = unplaceable_reason(&demand, &agents);
        assert!(reason.contains("2/2 nodes: not enough free CPU (needs 1000m)"));
        assert!(reason.contains("1/2 nodes: no KVM support"));
        assert!(!reason.contains("memory"));
    }

    fn master(tainted: bool) -> AgentResources {
        AgentResources {
            role: ROLE_MASTER.to_string(),
            tainted,
            ..agent(4000, 8, true)
        }
    }

    #[test]
    fn tainted_masters_never_receive_workloads() {
        let agents = vec![master(true)];
        assert_eq!(pick(&demand(None), &agents, Strategy::Spread), None);
    }

    #[test]
    fn tainted_masters_are_skipped_in_favour_of_workers() {
        let worker = agent(1500, 2, true);
        let agents = vec![master(true), worker.clone()];
        assert_eq!(
            pick(&demand(None), &agents, Strategy::Spread),
            Some(worker.agent_id)
        );
    }

    #[test]
    fn untainted_masters_accept_workloads() {
        let agents = vec![master(false)];
        assert_eq!(
            pick(&demand(None), &agents, Strategy::Spread),
            Some(agents[0].agent_id)
        );
    }

    #[test]
    fn excluded_workloads_stay_off_untainted_masters() {
        let agents = vec![master(false)];
        let excluded = Demand {
            exclude_masters: true,
            ..demand(None)
        };
        assert_eq!(pick(&excluded, &agents, Strategy::Spread), None);
    }

    #[test]
    fn pinned_workloads_only_land_on_the_node_holding_their_volumes() {
        let agents = vec![agent(7000, 14, true), agent(2000, 4, true)];
        let pinned = Demand {
            pinned_agent: Some(agents[1].agent_id),
            ..demand(None)
        };
        assert_eq!(
            pick(&pinned, &agents, Strategy::Spread),
            Some(agents[1].agent_id)
        );

        let stranded = Demand {
            pinned_agent: Some(Uuid::new_v4()),
            ..demand(None)
        };
        assert_eq!(pick(&stranded, &agents, Strategy::Spread), None);
        assert!(unplaceable_reason(&stranded, &agents)
            .contains("2/2 nodes: its volumes are stored on node"));
    }
}
