use uuid::Uuid;

use super::spec::DatabaseSpec;
use crate::managed_services::Progress;

const RUNNING: &str = "running";
const FAILED: &str = "failed";
pub const MAX_NODES: u8 = 5;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObservedNode {
    pub id: Uuid,
    pub name: String,
    pub status: String,
    pub outdated: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    Switchover { candidate: Option<String> },
    Remove(Uuid),
    Create(String),
}

pub fn node_name(database: &str, index: u8) -> String {
    format!("{database}-{index}")
}

pub fn desired_names(database: &str, spec: &DatabaseSpec) -> Vec<String> {
    (0..spec.nodes())
        .map(|index| node_name(database, index))
        .collect()
}

pub fn progress(desired: &[String], observed: &[ObservedNode]) -> Progress {
    let wanted = |node: &&ObservedNode| desired.contains(&node.name);
    Progress {
        ready: observed
            .iter()
            .filter(wanted)
            .filter(|node| node.status == RUNNING)
            .count(),
        desired: desired.len(),
        failed: observed.iter().filter(|node| node.status == FAILED).count(),
        surplus: observed.iter().filter(|node| !wanted(node)).count(),
    }
}

fn replace_step(desired: &[String], observed: &[ObservedNode], leader: &str) -> Option<Step> {
    let outdated: Vec<&ObservedNode> = observed.iter().filter(|node| node.outdated).collect();
    if let Some(replica) = outdated.iter().find(|node| node.name != leader) {
        return Some(Step::Remove(replica.id));
    }
    let last = outdated.first()?;
    if desired.len() == 1 {
        return Some(Step::Remove(last.id));
    }
    Some(Step::Switchover { candidate: None })
}

pub fn next_steps(
    desired: &[String],
    observed: &[ObservedNode],
    healthy_leader: Option<&str>,
) -> Vec<Step> {
    let missing: Vec<Step> = desired
        .iter()
        .filter(|name| !observed.iter().any(|node| node.name == **name))
        .map(|name| Step::Create(name.clone()))
        .collect();
    if !missing.is_empty() {
        return missing;
    }
    let Some(leader) = healthy_leader else {
        return Vec::new();
    };
    let surplus: Vec<&ObservedNode> = observed
        .iter()
        .filter(|node| !desired.contains(&node.name))
        .collect();
    if surplus.iter().any(|node| node.name == leader) {
        return vec![Step::Switchover {
            candidate: desired.first().cloned(),
        }];
    }
    if !surplus.is_empty() {
        return surplus.iter().map(|node| Step::Remove(node.id)).collect();
    }
    replace_step(desired, observed, leader)
        .into_iter()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::databases::spec::tests::spec;

    fn nodes(count: u8) -> Vec<ObservedNode> {
        (0..count)
            .map(|index| ObservedNode {
                id: Uuid::from_u128(u128::from(index)),
                name: node_name("db", index),
                status: RUNNING.into(),
                outdated: false,
            })
            .collect()
    }

    fn desired(replicas: u8) -> Vec<String> {
        desired_names("db", &spec(replicas))
    }

    #[test]
    fn all_missing_nodes_start_together_and_a_partial_run_continues() {
        assert_eq!(next_steps(&desired(2), &[], None).len(), 3);
        assert_eq!(
            next_steps(&desired(2), &nodes(2), None),
            [Step::Create("db-2".into())]
        );
    }

    #[test]
    fn a_leader_is_moved_before_it_is_removed() {
        assert_eq!(
            next_steps(&desired(2), &nodes(4), Some("db-3")),
            [Step::Switchover {
                candidate: Some("db-0".into())
            }]
        );
        assert_eq!(
            next_steps(&desired(2), &nodes(4), Some("db-0")),
            [Step::Remove(Uuid::from_u128(3))]
        );
    }

    #[test]
    fn outdated_nodes_are_replaced_one_at_a_time_with_the_leader_last() {
        let mut observed = nodes(3);
        observed.iter_mut().for_each(|node| node.outdated = true);
        assert_eq!(
            next_steps(&desired(2), &observed, Some("db-0")),
            [Step::Remove(Uuid::from_u128(1))]
        );
        observed[1].outdated = false;
        observed[2].outdated = false;
        assert_eq!(
            next_steps(&desired(2), &observed, Some("db-0")),
            [Step::Switchover { candidate: None }]
        );
    }

    #[test]
    fn nothing_is_removed_while_the_database_is_unhealthy() {
        let mut observed = nodes(4);
        observed[1].outdated = true;
        assert!(next_steps(&desired(2), &observed, None).is_empty());
    }
}
