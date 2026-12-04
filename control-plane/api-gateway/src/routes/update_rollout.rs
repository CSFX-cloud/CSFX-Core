use std::collections::HashMap;

use axum::http::StatusCode;
use etcd_client::{Client, GetOptions};
use serde::Serialize;
use shared::worker_fleet::{
    parse_fleet_entry, FleetReport, RolloutState, RolloutStatus, FLEET_PREFIX, ROLLOUT_STATE_KEY,
};

use super::update::etcd_get;

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct RolloutHost {
    pub id: String,
    pub wave: usize,
    pub reported_version: Option<String>,
    pub last_seen: Option<u64>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct RolloutView {
    pub version: String,
    pub status: RolloutStatus,
    pub wave: usize,
    pub wave_sizes: Vec<usize>,
    pub wave_started: u64,
    pub hosts: Vec<RolloutHost>,
}

pub async fn load(client: &mut Client) -> Result<Option<RolloutView>, StatusCode> {
    let Some(raw) = etcd_get(client, ROLLOUT_STATE_KEY).await? else {
        return Ok(None);
    };
    let state: RolloutState = serde_json::from_str(&raw).map_err(|e| {
        tracing::error!(error = %e, "unreadable worker rollout state");
        StatusCode::INTERNAL_SERVER_ERROR
    })?;
    let reports = fleet_reports(client).await?;
    Ok(Some(build_view(state, &reports)))
}

async fn fleet_reports(client: &mut Client) -> Result<Vec<FleetReport>, StatusCode> {
    let response = client
        .get(FLEET_PREFIX, Some(GetOptions::new().with_prefix()))
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "failed to read worker fleet from etcd");
            StatusCode::INTERNAL_SERVER_ERROR
        })?;
    Ok(response
        .kvs()
        .iter()
        .filter_map(|kv| parse_fleet_entry(kv.key_str().ok()?, kv.value_str().ok()?))
        .collect())
}

fn build_view(state: RolloutState, reports: &[FleetReport]) -> RolloutView {
    let by_host: HashMap<&str, &FleetReport> = reports
        .iter()
        .map(|report| (report.host.as_str(), report))
        .collect();
    let hosts = state
        .order
        .iter()
        .enumerate()
        .map(|(position, id)| {
            let report = by_host.get(id.as_str());
            RolloutHost {
                id: id.clone(),
                wave: state.wave_of(position),
                reported_version: report
                    .map(|report| report.version.clone())
                    .filter(|version| !version.is_empty()),
                last_seen: report.map(|report| report.seen),
            }
        })
        .collect();
    RolloutView {
        version: state.version,
        status: state.status,
        wave: state.wave,
        wave_sizes: state.sizes,
        wave_started: state.wave_started,
        hosts,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(host: &str, seen: u64, version: &str) -> FleetReport {
        FleetReport {
            host: host.to_string(),
            seen,
            version: version.to_string(),
        }
    }

    #[test]
    fn hosts_carry_their_wave_and_reported_version() {
        let state = RolloutState {
            version: "0.43.0".to_string(),
            order: vec!["a".to_string(), "b".to_string(), "c".to_string()],
            sizes: vec![1, 2],
            wave: 1,
            wave_started: 100,
            status: RolloutStatus::Running,
        };
        let view = build_view(state, &[report("a", 90, "0.43.0"), report("b", 95, "")]);
        assert_eq!(
            view.hosts,
            vec![
                RolloutHost {
                    id: "a".to_string(),
                    wave: 0,
                    reported_version: Some("0.43.0".to_string()),
                    last_seen: Some(90)
                },
                RolloutHost {
                    id: "b".to_string(),
                    wave: 1,
                    reported_version: None,
                    last_seen: Some(95)
                },
                RolloutHost {
                    id: "c".to_string(),
                    wave: 2,
                    reported_version: None,
                    last_seen: None
                },
            ]
        );
        assert_eq!(view.wave_sizes, vec![1, 2]);
    }
}
