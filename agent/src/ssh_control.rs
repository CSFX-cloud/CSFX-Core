use std::path::Path;

use tokio::process::Command;
use tracing::{info, warn};

use anyhow::{ensure, Context, Result};
use csfx_agent_api::{SshTrust, SSH_TRUST_PREFIX, SSH_TRUST_SIGNER};

use crate::config::load_config;
use crate::proxy_ticket::TicketTrust;
use crate::update_watch::write_atomic;

const SSH_UNIT: &str = "sshd.service";
const USER_CA_FILE: &str = "/var/lib/csfx-agent/ssh-user-ca.pub";
const SUDO_KEYS_FILE: &str = "/var/lib/csfx-agent/ssh-sudo-keys";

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

fn parse_trust(statement: &str) -> Result<SshTrust> {
    let body = statement
        .strip_prefix(SSH_TRUST_PREFIX)
        .context("statement names no ssh trust")?;
    let trust: SshTrust = serde_json::from_str(body).context("malformed ssh trust")?;
    let mut keys = std::iter::once(&trust.user_ca).chain(&trust.sudo_keys);
    ensure!(keys.all(|key| is_single_key(key)), "malformed ssh key");
    Ok(trust)
}

fn verified_trust(signed: &str) -> Result<SshTrust> {
    parse_trust(&TicketTrust::load()?.verify_statement(signed, SSH_TRUST_SIGNER)?)
}

async fn store_keys(path: &str, keys: &[String]) {
    let content: String = keys.iter().map(|key| format!("{key}\n")).collect();
    let current = tokio::fs::read_to_string(path).await;
    if current.is_ok_and(|current| current == content) {
        return;
    }
    match write_atomic(Path::new(path), &content).await {
        Ok(()) => info!(path = path, keys = keys.len(), "trusted ssh keys updated"),
        Err(err) => warn!(path = path, error = %err, "failed to write trusted ssh keys"),
    }
}

pub async fn apply_trust(signed: &str) {
    match verified_trust(signed) {
        Ok(trust) => {
            store_keys(USER_CA_FILE, &[trust.user_ca]).await;
            store_keys(SUDO_KEYS_FILE, &trust.sudo_keys).await;
        }
        Err(err) => {
            warn!(error = %err, "ignoring ssh trust without a valid registry statement")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_single_line_keys_are_trusted() {
        assert!(is_single_key("ssh-ed25519 AAAA"));
        assert!(!is_single_key(""));
        assert!(!is_single_key("ssh-ed25519 AAAA\nssh-ed25519 BBBB"));
    }

    #[test]
    fn trust_is_read_only_from_a_clean_trust_statement() {
        let trust = SshTrust {
            user_ca: "ssh-ed25519 AAAA".to_string(),
            sudo_keys: vec!["sk-ssh-ed25519@openssh.com BBBB".to_string()],
        };
        let body = serde_json::to_string(&trust).unwrap();
        let statement = format!("{SSH_TRUST_PREFIX}{body}");
        assert_eq!(parse_trust(&statement).unwrap(), trust);
        assert!(parse_trust(&body).is_err());
        let hidden = statement.replace("BBBB", "BBBB\\nssh-ed25519 CCCC");
        assert!(parse_trust(&hidden).is_err());
    }
}
