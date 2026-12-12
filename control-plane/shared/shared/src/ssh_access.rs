use crate::settings_store;
use chrono::{DateTime, Utc};
use sea_orm::{ConnectionTrait, DbErr};
use serde::{Deserialize, Serialize};

pub const SSH_ACCESS_KEY: &str = "ssh.access";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SshAccess {
    pub enabled: bool,
    pub expires_at: Option<DateTime<Utc>>,
}

impl SshAccess {
    pub fn is_open_at(&self, now: DateTime<Utc>) -> bool {
        self.enabled && self.expires_at.is_none_or(|expires_at| expires_at > now)
    }

    pub fn is_open(&self) -> bool {
        self.is_open_at(Utc::now())
    }
}

pub async fn load(db: &impl ConnectionTrait) -> Result<SshAccess, DbErr> {
    let Some(value) = settings_store::read(db, SSH_ACCESS_KEY).await? else {
        return Ok(SshAccess::default());
    };
    serde_json::from_value(value)
        .map_err(|err| DbErr::Custom(format!("invalid ssh access setting: {err}")))
}

pub async fn save(db: &impl ConnectionTrait, access: &SshAccess) -> Result<(), DbErr> {
    let value = serde_json::to_value(access)
        .map_err(|err| DbErr::Custom(format!("unserializable ssh access setting: {err}")))?;
    settings_store::write(db, SSH_ACCESS_KEY, value).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    #[test]
    fn closed_by_default() {
        assert!(!SshAccess::default().is_open());
    }

    #[test]
    fn expiry_closes_access() {
        let now = Utc::now();
        let access = SshAccess {
            enabled: true,
            expires_at: Some(now + Duration::hours(1)),
        };
        assert!(access.is_open_at(now));
        assert!(!access.is_open_at(now + Duration::hours(2)));
    }

    #[test]
    fn unlimited_stays_open() {
        let access = SshAccess {
            enabled: true,
            expires_at: None,
        };
        assert!(access.is_open_at(Utc::now() + Duration::days(3650)));
    }
}
