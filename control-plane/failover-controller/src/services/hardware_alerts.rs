use entity::entities::agents;
use sea_orm::DatabaseConnection;

use crate::db::agent_metrics::SustainedFloor;
use crate::db::events::{self, OpenEvents};

pub const SUSTAINED_WINDOW_SECS: i64 = 300;
const CPU_THRESHOLD_PERCENT: f32 = 90.0;
const MEMORY_THRESHOLD_PERCENT: f32 = 90.0;
const DISK_THRESHOLD_PERCENT: f32 = 85.0;

struct ThresholdRule {
    event_type: &'static str,
    severity: &'static str,
    threshold: f32,
    label: &'static str,
}

const RULES: &[ThresholdRule] = &[
    ThresholdRule {
        event_type: "high_cpu",
        severity: "warning",
        threshold: CPU_THRESHOLD_PERCENT,
        label: "CPU usage",
    },
    ThresholdRule {
        event_type: "high_memory",
        severity: "warning",
        threshold: MEMORY_THRESHOLD_PERCENT,
        label: "Memory usage",
    },
    ThresholdRule {
        event_type: "high_disk",
        severity: "warning",
        threshold: DISK_THRESHOLD_PERCENT,
        label: "Disk usage",
    },
];

fn floor_value(floor: &SustainedFloor, event_type: &str) -> Option<f32> {
    match event_type {
        "high_cpu" => Some(floor.cpu),
        "high_memory" => Some(floor.memory),
        "high_disk" => Some(floor.disk),
        _ => None,
    }
}

pub const EVENT_TYPES: [&str; 3] = ["high_cpu", "high_memory", "high_disk"];

pub async fn check_agent(
    db: &DatabaseConnection,
    agent: &agents::Model,
    open: &OpenEvents,
    floor: Option<&SustainedFloor>,
) {
    for rule in RULES {
        let sustained = floor
            .and_then(|floor| floor_value(floor, rule.event_type))
            .is_some_and(|value| value > rule.threshold);
        let existing = open.get(&(agent.id, rule.event_type.to_string()));

        match (sustained, existing) {
            (true, None) => {
                let message = format!(
                    "{} above {:.0}% for {}m",
                    rule.label,
                    rule.threshold,
                    SUSTAINED_WINDOW_SECS / 60
                );
                if let Err(e) = events::insert_with_severity(
                    db,
                    Some(agent.id),
                    rule.event_type,
                    rule.severity,
                    Some(message.clone()),
                    None,
                    None,
                )
                .await
                {
                    crate::log_error!(
                        "hardware_alerts",
                        &format!(
                            "Failed to insert alert agent_id={} rule={} err={}",
                            agent.id, rule.event_type, e
                        )
                    );
                    continue;
                }
                crate::log_warn!(
                    "hardware_alerts",
                    &format!(
                        "agent_id={} alert={} message={}",
                        agent.id, rule.event_type, message
                    )
                );
            }
            (false, Some(open_event)) => {
                if let Err(e) = events::resolve(db, open_event.id).await {
                    crate::log_error!(
                        "hardware_alerts",
                        &format!(
                            "Failed to resolve alert agent_id={} rule={} err={}",
                            agent.id, rule.event_type, e
                        )
                    );
                    continue;
                }
                crate::log_info!(
                    "hardware_alerts",
                    &format!("agent_id={} alert={} resolved", agent.id, rule.event_type)
                );
            }
            _ => {}
        }
    }
}
