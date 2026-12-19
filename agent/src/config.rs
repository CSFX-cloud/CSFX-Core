use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;
use uuid::Uuid;

pub const MGMT_WG_PORT: u16 = 51820;
const STATE_DIR: &str = "/var/lib/csfx-agent";
const CREDENTIALS_FILE: &str = "/var/lib/csfx-agent/credentials";
const CONFIG_FILE: &str = "/var/lib/csfx-agent/config.json";
const GATEWAY_OVERRIDE_FILE: &str = "/var/lib/csfx-agent/gateway-url";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DaemonConfig {
    pub gateway_url: String,
    pub agent_id: Uuid,
    pub heartbeat_interval_secs: u64,
    #[serde(default)]
    pub wg_tunnel_ip: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Credentials {
    pub api_key: String,
}

pub fn is_registered() -> bool {
    Path::new(CREDENTIALS_FILE).exists() && Path::new(CONFIG_FILE).exists()
}

pub fn clear_registration() -> Result<()> {
    for file in [CREDENTIALS_FILE, CONFIG_FILE] {
        match std::fs::remove_file(file) {
            Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
                return Err(err).with_context(|| format!("Failed to remove {file}"));
            }
            _ => {}
        }
    }
    Ok(())
}

pub fn load_config() -> Result<DaemonConfig> {
    let data = std::fs::read_to_string(CONFIG_FILE).context("Failed to read daemon config")?;
    serde_json::from_str(&data).context("Failed to parse daemon config")
}

pub fn save_config(config: &DaemonConfig) -> Result<()> {
    std::fs::create_dir_all(STATE_DIR).context("Failed to create state directory")?;
    let data = serde_json::to_string_pretty(config).context("Failed to serialize config")?;
    std::fs::write(CONFIG_FILE, data).context("Failed to write daemon config")
}

pub fn agent_port() -> Option<u16> {
    std::env::var("CSFX_AGENT_PORT")
        .ok()
        .and_then(|value| value.parse().ok())
}

pub fn is_loopback_url(url: &str) -> bool {
    url.contains("//localhost") || url.contains("//127.")
}

pub fn load_gateway_override() -> Option<String> {
    let value = std::fs::read_to_string(GATEWAY_OVERRIDE_FILE).ok()?;
    let trimmed = value.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

pub fn save_gateway_override(url: &str) -> Result<()> {
    std::fs::create_dir_all(STATE_DIR).context("Failed to create state directory")?;
    std::fs::write(GATEWAY_OVERRIDE_FILE, url).context("Failed to write gateway override")
}

pub fn load_credentials() -> Result<Credentials> {
    let api_key = std::fs::read_to_string(CREDENTIALS_FILE)
        .context("Failed to read credentials file")?
        .trim()
        .to_string();
    Ok(Credentials { api_key })
}

pub fn save_credentials(api_key: &str) -> Result<()> {
    std::fs::create_dir_all(STATE_DIR).context("Failed to create state directory")?;
    std::fs::write(CREDENTIALS_FILE, api_key).context("Failed to write credentials")?;
    set_permissions_600(CREDENTIALS_FILE)
}

#[cfg(unix)]
fn set_permissions_600(path: &str) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let perms = std::fs::Permissions::from_mode(0o600);
    std::fs::set_permissions(path, perms).context("Failed to set credentials file permissions")
}

#[cfg(not(unix))]
fn set_permissions_600(_path: &str) -> Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_urls_are_detected() {
        assert!(is_loopback_url("https://localhost:8000"));
        assert!(is_loopback_url("http://127.0.0.1:8000"));
        assert!(!is_loopback_url("https://10.0.0.5:8000"));
    }

    #[test]
    fn daemon_config_defaults_missing_tunnel_ip() {
        let id = Uuid::new_v4();
        let raw = format!(
            r#"{{"gateway_url":"https://gw","agent_id":"{id}","heartbeat_interval_secs":15}}"#
        );
        let config: DaemonConfig = serde_json::from_str(&raw).unwrap();
        assert_eq!(config.agent_id, id);
        assert_eq!(config.heartbeat_interval_secs, 15);
        assert!(config.wg_tunnel_ip.is_none());
    }
}
