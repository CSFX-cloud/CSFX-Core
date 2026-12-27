use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::{
    helper_socket::{self, SocketError, VAULT_PRINCIPAL_SOCKET},
    openbao::{OpenBao, OpenBaoError},
};

pub const KV_MOUNT: &str = "csfx-kv";
const MAX_PRINCIPAL_LENGTH: usize = 63;
const MAX_SCOPE_LENGTH: usize = 127;
const HELPER_CONFIRMATION: &str = "ok";

#[derive(Debug, thiserror::Error)]
pub enum PrincipalError {
    #[error("{0}")]
    Invalid(&'static str),
    #[error(transparent)]
    Store(#[from] OpenBaoError),
    #[error(transparent)]
    Helper(#[from] SocketError),
}

async fn request_helper(socket: &str, command: &str) -> Result<(), PrincipalError> {
    let reply = helper_socket::request(socket, command).await?;
    if reply.trim() != HELPER_CONFIRMATION {
        return Err(SocketError::Refused("change was not confirmed".to_string()).into());
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultPrincipal {
    pub resource_group_id: Uuid,
    pub vault_id: Uuid,
    pub principal: String,
    #[serde(default)]
    pub scopes: Vec<String>,
}

pub fn role_name(vault_id: Uuid, principal: &str) -> String {
    format!("csfx-vault-{vault_id}-{principal}")
}

pub fn validate_principal(principal: &str) -> Result<(), &'static str> {
    let valid = !principal.is_empty()
        && principal.len() <= MAX_PRINCIPAL_LENGTH
        && principal
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.');
    if valid {
        Ok(())
    } else {
        Err("principal may only contain letters, digits, underscore, hyphen and dot")
    }
}

pub fn validate_scope(scope: &str) -> Result<(), &'static str> {
    let valid = !scope.is_empty()
        && scope.len() <= MAX_SCOPE_LENGTH
        && scope
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '*');
    if valid {
        Ok(())
    } else {
        Err("scope may only contain letters, digits, underscore, hyphen and asterisk")
    }
}

impl VaultPrincipal {
    pub fn role(&self) -> String {
        role_name(self.vault_id, &self.principal)
    }

    pub fn policy(&self) -> String {
        let prefix = format!("rg/{}/{}", self.resource_group_id, self.vault_id);
        self.scopes
            .iter()
            .map(|scope| {
                format!(
                    "path \"{KV_MOUNT}/data/{prefix}/{scope}\" {{\n  capabilities = [\"read\"]\n}}\n"
                )
            })
            .collect()
    }

    fn helper_command(&self, verb: &str) -> String {
        let mut command = format!(
            "{verb} {} {} {}",
            self.resource_group_id, self.vault_id, self.principal
        );
        for scope in &self.scopes {
            command.push(' ');
            command.push_str(scope);
        }
        command
    }

    fn validate(&self) -> Result<(), PrincipalError> {
        validate_principal(&self.principal).map_err(PrincipalError::Invalid)?;
        for scope in &self.scopes {
            validate_scope(scope).map_err(PrincipalError::Invalid)?;
        }
        Ok(())
    }

    pub async fn apply(&self, bao: &OpenBao) -> Result<(), PrincipalError> {
        self.validate()?;
        if self.scopes.is_empty() {
            return self.remove(bao).await;
        }
        if let Some(socket) = helper_socket::path(VAULT_PRINCIPAL_SOCKET) {
            return request_helper(&socket, &self.helper_command("apply")).await;
        }
        let role = self.role();
        let policy = json!({ "policy": self.policy() });
        bao.request(
            Method::PUT,
            &format!("sys/policies/acl/{role}"),
            Some(&policy),
        )
        .await?;
        let definition = json!({
            "token_policies": [role],
            "token_ttl": "1h",
            "token_max_ttl": "24h",
            "secret_id_num_uses": 1,
            "secret_id_ttl": "10m",
        });
        bao.request(
            Method::POST,
            &format!("auth/approle/role/{role}"),
            Some(&definition),
        )
        .await?;
        Ok(())
    }

    pub async fn remove(&self, bao: &OpenBao) -> Result<(), PrincipalError> {
        if validate_principal(&self.principal).is_err() {
            return Ok(());
        }
        if let Some(socket) = helper_socket::path(VAULT_PRINCIPAL_SOCKET) {
            return request_helper(&socket, &self.helper_command("remove")).await;
        }
        let role = self.role();
        bao.delete_ignoring_missing(&format!("auth/approle/role/{role}"))
            .await?;
        bao.delete_ignoring_missing(&format!("sys/policies/acl/{role}"))
            .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn principal(scopes: &[&str]) -> VaultPrincipal {
        VaultPrincipal {
            resource_group_id: Uuid::nil(),
            vault_id: Uuid::nil(),
            principal: "web".to_string(),
            scopes: scopes.iter().map(|scope| scope.to_string()).collect(),
        }
    }

    #[test]
    fn policy_is_read_only_and_limited_to_requested_scopes() {
        let policy = principal(&["DATABASE_URL", "SMTP_*"]).policy();
        assert!(policy.contains("csfx-kv/data/rg/00000000-0000-0000-0000-000000000000/00000000-0000-0000-0000-000000000000/DATABASE_URL"));
        assert_eq!(policy.matches("path \"").count(), 2);
        assert!(!policy.contains("update") && !policy.contains("delete"));
    }

    #[test]
    fn helper_commands_carry_only_validated_fields() {
        let id = Uuid::nil();
        assert_eq!(
            principal(&["DATABASE_URL", "SMTP_*"]).helper_command("apply"),
            format!("apply {id} {id} web DATABASE_URL SMTP_*")
        );
        assert_eq!(
            principal(&[]).helper_command("remove"),
            format!("remove {id} {id} web")
        );
    }

    #[tokio::test]
    async fn helper_replies_without_confirmation_are_errors() {
        for (reply, confirmed) in [("ok\n", true), ("", false), ("error denied\n", false)] {
            let path = std::env::temp_dir().join(format!("csfx-principals-{}", Uuid::new_v4()));
            let listener = tokio::net::UnixListener::bind(&path).unwrap();
            let server = tokio::spawn(async move {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut command = String::new();
                stream.read_to_string(&mut command).await.unwrap();
                stream.write_all(reply.as_bytes()).await.unwrap();
            });
            let result = request_helper(path.to_str().unwrap(), "remove").await;
            assert_eq!(result.is_ok(), confirmed, "{reply}");
            server.await.unwrap();
            std::fs::remove_file(path).unwrap();
        }
    }

    #[test]
    fn injected_scopes_and_principals_are_refused() {
        assert!(principal(&["X\" {}\npath \"*"]).validate().is_err());
        let mut traversal = principal(&["A"]);
        traversal.principal = "../../sys".to_string();
        assert!(traversal.validate().is_err());
        assert!(principal(&["SMTP_*", "A-b_1"]).validate().is_ok());
        assert!(validate_principal("user@example.com").is_err());
    }
}
