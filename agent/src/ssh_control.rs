use std::path::Path;

use tokio::process::Command;
use tracing::{info, warn};

use anyhow::{Context, Result};

use crate::config::load_config;
use crate::update_watch::write_atomic;

const SSH_UNIT: &str = "sshd.service";
const USER_CA_FILE: &str = "/var/lib/csfx-agent/ssh-user-ca.pub";

pub fn control_enabled() -> bool {
    std::env::var("CSFX_SSH_CONTROL").is_ok_and(|value| value == "1")
}

async fn is_active() -> bool {
    Command::new("systemctl")
        .args(["is-active", "--quiet", SSH_UNIT])
        .status()
        .await
        .is_ok_and(|status| status.success())
}

pub async fn apply(desired: bool) {
    if is_active().await == desired {
        return;
    }
    let action = if desired { "start" } else { "stop" };
    match Command::new("systemctl")
        .args([action, SSH_UNIT])
        .output()
        .await
    {
        Ok(output) if output.status.success() => {
            info!(unit = SSH_UNIT, action = action, "ssh access changed");
        }
        Ok(output) => warn!(
            unit = SSH_UNIT,
            action = action,
            stderr = %String::from_utf8_lossy(&output.stderr).trim(),
            "failed to change ssh access"
        ),
        Err(err) => {
            warn!(unit = SSH_UNIT, action = action, error = %err, "failed to run systemctl")
        }
    }
}

pub fn print_principals(username: Option<String>) -> Result<()> {
    if username.as_deref() != Some(csfx_agent_api::SSH_LOGIN_USER) {
        return Ok(());
    }
    let config = load_config().context("Failed to load daemon config")?;
    println!("{}", csfx_agent_api::ssh_principal(config.agent_id));
    Ok(())
}

fn is_single_key(public_key: &str) -> bool {
    !public_key.is_empty() && public_key.lines().count() == 1
}

pub async fn trust_user_ca(public_key: &str) {
    let public_key = public_key.trim();
    if !is_single_key(public_key) {
        warn!("ignoring malformed ssh user ca");
        return;
    }
    let current = tokio::fs::read_to_string(USER_CA_FILE).await;
    if current.is_ok_and(|current| current.trim() == public_key) {
        return;
    }
    match write_atomic(Path::new(USER_CA_FILE), &format!("{public_key}\n")).await {
        Ok(()) => info!(path = USER_CA_FILE, "ssh user ca updated"),
        Err(err) => warn!(path = USER_CA_FILE, error = %err, "failed to write ssh user ca"),
    }
}

#[cfg(test)]
mod tests {
    use super::is_single_key;

    #[test]
    fn only_a_single_ca_line_is_trusted() {
        assert!(is_single_key("ssh-ed25519 AAAA"));
        assert!(!is_single_key(""));
        assert!(!is_single_key("ssh-ed25519 AAAA\nssh-ed25519 BBBB"));
    }
}
