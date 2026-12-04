use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const FLEET_PREFIX: &str = "/csfx/updater/fleet/";
pub const ROLLOUT_HOSTS_KEY: &str = "/csfx/updater/rollout/hosts";
pub const ROLLOUT_STATE_KEY: &str = "/csfx/updater/rollout/state";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RolloutStatus {
    Running,
    Halted,
    Complete,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct RolloutState {
    pub version: String,
    pub order: Vec<String>,
    pub sizes: Vec<usize>,
    pub wave: usize,
    pub wave_started: u64,
    pub status: RolloutStatus,
}

impl RolloutState {
    pub fn wave_of(&self, position: usize) -> usize {
        self.sizes
            .iter()
            .position(|size| position < *size)
            .unwrap_or(self.sizes.len())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FleetReport {
    pub host: String,
    pub seen: u64,
    pub version: String,
}

pub fn fleet_key(agent_id: Uuid) -> String {
    format!("{FLEET_PREFIX}{agent_id}")
}

pub fn fleet_value(seen_unix_secs: u64, release_version: &str) -> String {
    format!("{seen_unix_secs}|{release_version}")
}

pub fn parse_fleet_entry(key: &str, value: &str) -> Option<FleetReport> {
    let host = key.strip_prefix(FLEET_PREFIX)?;
    let (seen, version) = value.split_once('|')?;
    Some(FleetReport {
        host: host.to_string(),
        seen: seen.parse().ok()?,
        version: version.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(order: usize, sizes: Vec<usize>) -> RolloutState {
        RolloutState {
            version: "0.43.0".to_string(),
            order: (0..order).map(|index| format!("h{index}")).collect(),
            sizes,
            wave: 0,
            wave_started: 0,
            status: RolloutStatus::Running,
        }
    }

    #[test]
    fn fleet_entries_round_trip() {
        let agent_id = Uuid::new_v4();
        let report = parse_fleet_entry(&fleet_key(agent_id), &fleet_value(42, "0.3.0"))
            .expect("valid entry");
        assert_eq!(
            report,
            FleetReport {
                host: agent_id.to_string(),
                seen: 42,
                version: "0.3.0".to_string()
            }
        );
        assert_eq!(fleet_value(42, ""), "42|");
    }

    #[test]
    fn malformed_fleet_entries_are_rejected() {
        assert!(parse_fleet_entry("/other/key", "1|0.3.0").is_none());
        assert!(parse_fleet_entry(&format!("{FLEET_PREFIX}h1"), "no-separator").is_none());
        assert!(parse_fleet_entry(&format!("{FLEET_PREFIX}h1"), "soon|0.3.0").is_none());
    }

    #[test]
    fn hosts_map_to_the_wave_that_admits_them() {
        let rollout = state(8, vec![1, 2, 5]);
        let waves: Vec<usize> = (0..8).map(|position| rollout.wave_of(position)).collect();
        assert_eq!(waves, vec![0, 1, 2, 2, 2, 3, 3, 3]);
    }

    #[test]
    fn rollout_state_reads_the_updater_format() {
        let raw = r#"{"version":"0.43.0","order":["a","b"],"sizes":[1,2],"wave":1,"wave_started":10,"status":"halted"}"#;
        let parsed: RolloutState = serde_json::from_str(raw).expect("valid state");
        assert_eq!(parsed.status, RolloutStatus::Halted);
        assert_eq!(parsed.wave, 1);
    }
}
