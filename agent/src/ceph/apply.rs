use anyhow::{bail, ensure, Context, Result};
use csfx_agent_api::ceph::{CephNodePlan, OsdBacking};
use std::net::IpAddr;
use tracing::info;

use super::{conf, mon, osd};

pub const PLAN_PATH: &str = "/var/lib/csfx-agent/ceph/plan.json";

pub async fn run_in_unit(action: Option<String>, argument: Option<String>) -> Result<()> {
    match action.as_deref() {
        Some("apply") => apply().await,
        Some("osd-attach") => osd::attach_for_unit(argument).await,
        _ => bail!("unknown ceph unit action"),
    }
}

async fn apply() -> Result<()> {
    let Ok(raw) = std::fs::read_to_string(PLAN_PATH) else {
        info!("No ceph plan on this node");
        return Ok(());
    };
    let plan: CephNodePlan = serde_json::from_str(&raw).context("Invalid ceph plan")?;
    validate(&plan)?;
    conf::write_conf(&plan)?;
    mon::remove_stale(&plan).await;
    osd::remove_stale(&plan).await;

    let mut failures = Vec::new();
    if let Some(id) = &plan.mon_id {
        let monitor = match mon::ensure_mon(&plan, id).await {
            Ok(()) => mon::ensure_mgr(id).await,
            Err(e) => Err(e),
        };
        failures.extend(monitor.err());
    }
    if let Some(osd) = &plan.osd {
        failures.extend(osd::ensure_osd(osd).await.err());
    }
    if !failures.is_empty() {
        let reasons: Vec<String> = failures.iter().map(|e| format!("{e:#}")).collect();
        bail!("ceph apply incomplete: {}", reasons.join("; "));
    }
    info!(mon = ?plan.mon_id, osd = ?plan.osd.as_ref().map(|osd| osd.id), "Ceph plan applied");
    Ok(())
}

fn validate(plan: &CephNodePlan) -> Result<()> {
    uuid::Uuid::parse_str(&plan.fsid).context("plan has an invalid fsid")?;
    plan.public_addr
        .parse::<IpAddr>()
        .context("plan has an invalid public address")?;
    ensure!(!plan.mons.is_empty(), "plan names no monitors");
    for mon in &plan.mons {
        ensure!(is_daemon_name(&mon.id), "plan has an invalid monitor id");
        mon.addr
            .parse::<IpAddr>()
            .context("plan has an invalid monitor address")?;
    }
    if let Some(id) = &plan.mon_id {
        ensure!(is_daemon_name(id), "plan has an invalid monitor id");
    }
    if let Some(osd) = &plan.osd {
        uuid::Uuid::parse_str(&osd.uuid).context("plan has an invalid osd uuid")?;
        ensure!(
            osd.key
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+/=".contains(c)),
            "plan has an invalid osd key"
        );
        if let OsdBacking::Device { path } = &osd.backing {
            ensure!(
                path.strip_prefix("/dev/")
                    .is_some_and(|name| !name.is_empty() && !name.contains("..")),
                "plan has an invalid osd device"
            );
        }
    }
    Ok(())
}

fn is_daemon_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 32 && name.chars().all(|c| c.is_ascii_alphanumeric())
}

#[cfg(test)]
mod tests {
    use super::*;
    use csfx_agent_api::ceph::{CephMon, OsdPlan};

    fn plan() -> CephNodePlan {
        CephNodePlan {
            fsid: uuid::Uuid::new_v4().to_string(),
            public_addr: "10.100.0.3".to_string(),
            mons: vec![CephMon {
                id: "m01234567".to_string(),
                addr: "10.100.0.2".to_string(),
            }],
            mon_id: None,
            osd: Some(OsdPlan {
                id: 1,
                uuid: uuid::Uuid::new_v4().to_string(),
                key: "AQBCEJNa3s8nHRAANvdsr93KqzBznuIWm2gOGg==".to_string(),
                backing: OsdBacking::Device {
                    path: "/dev/vdc".to_string(),
                },
            }),
            admin: false,
        }
    }

    #[test]
    fn well_formed_plans_pass() {
        validate(&plan()).unwrap();
    }

    #[test]
    fn hostile_plans_are_refused_before_root_acts_on_them() {
        let mut bad_mon = plan();
        bad_mon.mon_id = Some("ma; rm -rf /".to_string());
        let mut bad_device = plan();
        bad_device.osd.as_mut().unwrap().backing = OsdBacking::Device {
            path: "/dev/../etc/passwd".to_string(),
        };
        let mut outside_dev = plan();
        outside_dev.osd.as_mut().unwrap().backing = OsdBacking::Device {
            path: "/etc/passwd".to_string(),
        };
        let mut bad_key = plan();
        bad_key.osd.as_mut().unwrap().key = "k\n[client.admin]".to_string();
        let mut bad_addr = plan();
        bad_addr.public_addr = "10.100.0.3 --inject".to_string();
        let mut no_mons = plan();
        no_mons.mons.clear();
        for hostile in [bad_mon, bad_device, outside_dev, bad_key, bad_addr, no_mons] {
            assert!(validate(&hostile).is_err());
        }
    }
}
