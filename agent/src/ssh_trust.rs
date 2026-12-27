use std::path::{Path, PathBuf};

use anyhow::{ensure, Context, Result};
use csfx_agent_api::{ssh_principal, ssh_trust::SshTrust, SSH_LOGIN_USER};
use tracing::{info, warn};

use crate::cmd;
use crate::join::JoinTicket;
use crate::pki::AgentPki;
use crate::proxy_ticket::TicketTrust;
use crate::update_watch::write_atomic;

const TRUST_UNIT: &str = "csfx-ssh-trust.service";
const TRUST_DIR: &str = "/var/lib/csfx-ssh";
const TICKET_FILE: &str = "/var/lib/csfx-agent/ssh-trust.ticket";
const CLUSTER_CA_FILE: &str = "/etc/csfx/ca.crt";
const RENEWAL_SECS: i64 = 24 * 60 * 60;
const ISSUED_AT_PREFIX: &str = "# issued_at=";

pub async fn hand_over(ticket: &str) {
    if !Path::new(TRUST_DIR).is_dir() {
        return;
    }
    if let Err(error) = request_install(ticket).await {
        warn!(unit = TRUST_UNIT, error = %format!("{error:#}"), "ssh trust not installed");
    }
}

async fn request_install(ticket: &str) -> Result<()> {
    let trust = TicketTrust::load()?.verify_ssh_trust(ticket)?;
    if is_installed(Path::new(TRUST_DIR), &trust) {
        return Ok(());
    }
    write_atomic(Path::new(TICKET_FILE), ticket).await?;
    cmd::run_ok("systemctl", &["start", TRUST_UNIT], &[]).await
}

pub async fn install_in_unit() -> Result<()> {
    let ticket = std::fs::read_to_string(TICKET_FILE).context("Failed to read ssh trust ticket")?;
    let trust = cluster_trust()?.verify_ssh_trust(&ticket)?;
    install(Path::new(TRUST_DIR), &trust).await?;
    info!(agent_id = %trust.agent_id, issued_at = trust.issued_at, "ssh trust installed");
    Ok(())
}

fn cluster_trust() -> Result<TicketTrust> {
    let Some(join) = JoinTicket::from_env()? else {
        let pem = std::fs::read_to_string(CLUSTER_CA_FILE)
            .with_context(|| format!("Failed to read {CLUSTER_CA_FILE}"))?;
        return TicketTrust::from_pem(&pem);
    };
    let pem = AgentPki::load_ca_pem()?;
    join.verify_ca(&pem)?;
    TicketTrust::from_pem(&pem)
}

fn user_ca_file(directory: &Path) -> PathBuf {
    directory.join("user-ca.pub")
}

fn principals_file(directory: &Path) -> PathBuf {
    directory.join("principals").join(SSH_LOGIN_USER)
}

fn is_installed(directory: &Path, trust: &SshTrust) -> bool {
    let has_line = |path: PathBuf, expected: &str| {
        std::fs::read_to_string(path).is_ok_and(|content| content.lines().last() == Some(expected))
    };
    let is_fresh = installed_issue_time(directory)
        .is_some_and(|installed| trust.issued_at - installed < RENEWAL_SECS);
    is_fresh
        && has_line(user_ca_file(directory), &trust.user_ca)
        && has_line(principals_file(directory), &ssh_principal(trust.agent_id))
}

fn installed_issue_time(directory: &Path) -> Option<i64> {
    let content = std::fs::read_to_string(user_ca_file(directory)).ok()?;
    let issued_at = content.lines().next()?.strip_prefix(ISSUED_AT_PREFIX)?;
    issued_at.parse().ok()
}

async fn install(directory: &Path, trust: &SshTrust) -> Result<()> {
    ensure!(
        installed_issue_time(directory).is_none_or(|installed| trust.issued_at >= installed),
        "ssh trust is older than the installed one issued_at={}",
        trust.issued_at
    );
    let principal = ssh_principal(trust.agent_id);
    write_atomic(&principals_file(directory), &format!("{principal}\n")).await?;
    let user_ca = format!("{ISSUED_AT_PREFIX}{}\n{}\n", trust.issued_at, trust.user_ca);
    write_atomic(&user_ca_file(directory), &user_ca).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn trust(issued_at: i64, user_ca: &str) -> SshTrust {
        SshTrust {
            agent_id: Uuid::from_u128(7),
            issued_at,
            user_ca: user_ca.to_string(),
        }
    }

    #[tokio::test]
    async fn a_rotated_ca_replaces_the_old_one_but_never_the_other_way() {
        let directory = std::env::temp_dir().join(format!("csfx-ssh-{}", Uuid::new_v4()));
        std::fs::create_dir_all(directory.join("principals")).unwrap();
        let old = trust(100, "ssh-ed25519 OLD");
        let rotated = trust(200, "ssh-ed25519 NEW");

        assert!(!is_installed(&directory, &old));
        install(&directory, &old).await.unwrap();
        assert!(is_installed(&directory, &old));
        assert!(!is_installed(&directory, &rotated));
        assert!(!is_installed(
            &directory,
            &trust(100 + RENEWAL_SECS, "ssh-ed25519 OLD")
        ));

        install(&directory, &rotated).await.unwrap();
        assert!(is_installed(&directory, &rotated));
        assert!(install(&directory, &old).await.is_err());
        assert!(is_installed(&directory, &rotated));
        assert_eq!(
            std::fs::read_to_string(principals_file(&directory)).unwrap(),
            format!("node-{}\n", Uuid::from_u128(7))
        );
        std::fs::remove_dir_all(&directory).unwrap();
    }
}
