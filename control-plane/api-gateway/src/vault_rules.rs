use entity::SystemSettings;
use regex::Regex;
use sea_orm::{DbConn, DbErr, EntityTrait};
use serde_json::{json, Value};

use crate::{settings_store, vault_service::VaultError};

const PATTERN_KEY: &str = "vault.secret_name_pattern";
const MAX_PATTERN_LENGTH: usize = 200;

fn compile(pattern: &str) -> Result<Regex, regex::Error> {
    Regex::new(&format!("^(?:{pattern})$"))
}

pub fn validate_pattern(pattern: &str) -> Result<(), VaultError> {
    if pattern.len() > MAX_PATTERN_LENGTH {
        return Err(VaultError::Invalid(
            "pattern must not exceed 200 characters",
        ));
    }
    compile(pattern)
        .map(drop)
        .map_err(|_| VaultError::Invalid("pattern is not a valid regular expression"))
}

pub async fn load_pattern(db: &DbConn) -> Result<Option<String>, DbErr> {
    let setting = SystemSettings::find_by_id(PATTERN_KEY).one(db).await?;
    Ok(setting
        .and_then(|row| row.value.as_str().map(str::to_string))
        .filter(|pattern| !pattern.is_empty()))
}

pub async fn save_pattern(db: &DbConn, pattern: Option<&str>) -> Result<(), VaultError> {
    let pattern = pattern.filter(|value| !value.is_empty());
    if let Some(pattern) = pattern {
        validate_pattern(pattern)?;
    }
    let value = pattern.map_or(Value::Null, |pattern| json!(pattern));
    settings_store::upsert(db, PATTERN_KEY.to_string(), value).await?;
    Ok(())
}

pub async fn ensure_name_allowed(db: &DbConn, name: &str) -> Result<(), VaultError> {
    let Some(pattern) = load_pattern(db).await? else {
        return Ok(());
    };
    let rule =
        compile(&pattern).map_err(|_| VaultError::Invalid("stored secret name rule is invalid"))?;
    if rule.is_match(name) {
        return Ok(());
    }
    Err(VaultError::Invalid(
        "secret name does not match the organization naming rule",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pattern_must_match_the_whole_name() {
        let rule = compile("[A-Z0-9_]+").unwrap();
        assert!(rule.is_match("GITHUB_TOKEN"));
        assert!(!rule.is_match("github_token"));
        assert!(!rule.is_match("GITHUB_TOKEN-2"));
        assert!(!rule.is_match("x GITHUB_TOKEN"));
    }

    #[test]
    fn alternation_cannot_escape_the_anchors() {
        let rule = compile("A|B").unwrap();
        assert!(rule.is_match("A"));
        assert!(!rule.is_match("AB"));
    }

    #[test]
    fn invalid_and_oversized_patterns_are_rejected() {
        assert!(validate_pattern("[A-Z").is_err());
        assert!(validate_pattern(&"a".repeat(201)).is_err());
        assert!(validate_pattern("[A-Z][A-Z0-9_]*").is_ok());
    }
}
