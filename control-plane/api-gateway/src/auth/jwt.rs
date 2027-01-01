use chrono::{Duration, Utc};
use jsonwebtoken::{
    decode, decode_header, encode, errors::ErrorKind, DecodingKey, EncodingKey, Header, TokenData,
    Validation,
};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::env;
use std::sync::{LazyLock, OnceLock};
use std::time::Duration as StdDuration;
use uuid::Uuid;

use crate::{export::manifest::sha256_hex, ttl_cache::TtlCache};

pub const TOKEN_LIFETIME_HOURS: i64 = 24;
const MIN_JWT_SECRET_BYTES: usize = 32;
const KEY_ID_LENGTH: usize = 16;
const TICKET_LIFETIME_SECONDS: i64 = 30;
const TICKET_REPLAY_WINDOW: StdDuration = StdDuration::from_secs(120);
const SESSION_AUDIENCE: &str = "csfx-session";
const TICKET_AUDIENCE: &str = "csfx-ticket";

static REDEEMED_TICKETS: LazyLock<TtlCache<()>> =
    LazyLock::new(|| TtlCache::new(TICKET_REPLAY_WINDOW));

static JWT_KEYS: OnceLock<JwtKeys> = OnceLock::new();

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum JwtSecretError {
    #[error("environment variable JWT_SECRET is not set")]
    Missing,
    #[error(
        "JWT_SECRET and JWT_SECRET_ACCEPTED must be at least {MIN_JWT_SECRET_BYTES} bytes long"
    )]
    TooShort,
}

#[derive(Debug)]
struct JwtKeys {
    signing: String,
    accepted: Option<String>,
}

impl JwtKeys {
    fn parse(signing: Option<String>, accepted: Option<String>) -> Result<Self, JwtSecretError> {
        Ok(Self {
            signing: parse_jwt_secret(signing)?,
            accepted: accepted
                .filter(|secret| !secret.is_empty())
                .map(|secret| parse_jwt_secret(Some(secret)))
                .transpose()?,
        })
    }

    fn from_env() -> Result<Self, JwtSecretError> {
        Self::parse(
            env::var("JWT_SECRET").ok(),
            env::var("JWT_SECRET_ACCEPTED").ok(),
        )
    }

    fn sign<T: Serialize>(&self, claims: &T) -> Result<String, jsonwebtoken::errors::Error> {
        let header = Header {
            kid: Some(key_id(&self.signing)),
            ..Header::default()
        };
        encode(
            &header,
            claims,
            &EncodingKey::from_secret(self.signing.as_ref())?,
        )
    }

    fn verify<T: DeserializeOwned + Clone>(
        &self,
        token: &str,
        audience: &str,
    ) -> Result<TokenData<T>, jsonwebtoken::errors::Error> {
        let requested = decode_header(token)?.kid;
        let validation = validation_for(audience);
        let mut outcome = Err(ErrorKind::InvalidSignature.into());
        for secret in std::iter::once(&self.signing).chain(&self.accepted) {
            if requested.as_ref().is_some_and(|id| *id != key_id(secret)) {
                continue;
            }
            outcome = decode(
                token,
                &DecodingKey::from_secret(secret.as_ref())?,
                &validation,
            );
            if outcome.is_ok() {
                break;
            }
        }
        outcome
    }
}

fn key_id(secret: &str) -> String {
    let mut id = sha256_hex(format!("csfx-jwt-key-id:{secret}").as_bytes());
    id.truncate(KEY_ID_LENGTH);
    id
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Claims {
    pub sub: String,
    pub aud: String,
    pub exp: i64,
    pub iat: i64,
    pub jti: Uuid,
    pub user_id: Uuid,
    pub username: String,
}

impl Claims {
    pub fn new(user_id: Uuid, username: String) -> Self {
        let now = Utc::now();
        let exp = now + Duration::hours(TOKEN_LIFETIME_HOURS);

        Claims {
            sub: user_id.to_string(),
            aud: SESSION_AUDIENCE.to_string(),
            exp: exp.timestamp(),
            iat: now.timestamp(),
            jti: Uuid::new_v4(),
            user_id,
            username,
        }
    }
}

pub fn create_jwt(user_id: Uuid, username: String) -> Result<String, jsonwebtoken::errors::Error> {
    jwt_keys().sign(&Claims::new(user_id, username))
}

fn validation_for(audience: &str) -> Validation {
    let mut validation = Validation::default();
    validation.set_audience(&[audience]);
    validation
}

pub fn verify_jwt(token: &str) -> Result<TokenData<Claims>, jsonwebtoken::errors::Error> {
    jwt_keys().verify(token, SESSION_AUDIENCE)
}

fn parse_jwt_secret(value: Option<String>) -> Result<String, JwtSecretError> {
    let secret = value.ok_or(JwtSecretError::Missing)?;
    if secret.len() < MIN_JWT_SECRET_BYTES {
        return Err(JwtSecretError::TooShort);
    }
    Ok(secret)
}

pub fn init_jwt_secret() -> Result<(), JwtSecretError> {
    let _ = JWT_KEYS.set(JwtKeys::from_env()?);
    Ok(())
}

fn jwt_keys() -> &'static JwtKeys {
    JWT_KEYS.get_or_init(|| JwtKeys::from_env().expect("JWT_SECRET is missing or too short"))
}

pub fn get_jwt_secret() -> &'static str {
    &jwt_keys().signing
}

pub const EXEC_PURPOSE: &str = "workload-exec";
pub const VNC_PURPOSE: &str = "workload-vnc";
pub const SERIAL_PURPOSE: &str = "workload-serial";
pub const NODE_METRICS_PURPOSE: &str = "node-metrics";
pub const INGRESS_AUTH_PURPOSE: &str = "ingress-auth";
pub const INGRESS_SESSION_SECONDS: i64 = 3600;
const INGRESS_AUDIENCE: &str = "csfx-ingress";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IngressClaims {
    pub aud: String,
    pub exp: i64,
    pub iat: i64,
    pub user_id: Uuid,
    pub host: String,
}

pub fn create_ingress_session(
    user_id: Uuid,
    host: &str,
) -> Result<String, jsonwebtoken::errors::Error> {
    let now = Utc::now();
    let claims = IngressClaims {
        aud: INGRESS_AUDIENCE.to_string(),
        exp: (now + Duration::seconds(INGRESS_SESSION_SECONDS)).timestamp(),
        iat: now.timestamp(),
        user_id,
        host: host.to_string(),
    };
    jwt_keys().sign(&claims)
}

pub fn verify_ingress_session(
    token: &str,
    host: &str,
) -> Result<IngressClaims, jsonwebtoken::errors::Error> {
    let data = jwt_keys().verify::<IngressClaims>(token, INGRESS_AUDIENCE)?;
    if data.claims.host != host {
        return Err(jsonwebtoken::errors::ErrorKind::InvalidToken.into());
    }
    Ok(data.claims)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TicketClaims {
    pub aud: String,
    pub jti: Uuid,
    pub subject: Uuid,
    pub user_id: Uuid,
    pub exp: i64,
    pub iat: i64,
    pub purpose: String,
}

pub fn create_ticket(
    purpose: &str,
    subject: Uuid,
    user_id: Uuid,
) -> Result<String, jsonwebtoken::errors::Error> {
    let now = Utc::now();
    let claims = TicketClaims {
        aud: TICKET_AUDIENCE.to_string(),
        jti: Uuid::new_v4(),
        subject,
        user_id,
        exp: (now + Duration::seconds(TICKET_LIFETIME_SECONDS)).timestamp(),
        iat: now.timestamp(),
        purpose: purpose.to_string(),
    };
    jwt_keys().sign(&claims)
}

pub fn verify_ticket(
    token: &str,
    purpose: &str,
    subject: Uuid,
) -> Result<TicketClaims, jsonwebtoken::errors::Error> {
    let data = jwt_keys().verify::<TicketClaims>(token, TICKET_AUDIENCE)?;

    if data.claims.purpose != purpose || data.claims.subject != subject {
        return Err(jsonwebtoken::errors::ErrorKind::InvalidToken.into());
    }

    if !REDEEMED_TICKETS.insert_if_absent(&data.claims.jti.to_string(), ()) {
        return Err(jsonwebtoken::errors::ErrorKind::InvalidToken.into());
    }

    Ok(data.claims)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticket_can_be_redeemed_once() {
        std::env::set_var("JWT_SECRET", "t".repeat(MIN_JWT_SECRET_BYTES));
        let subject = Uuid::new_v4();
        let ticket = create_ticket(EXEC_PURPOSE, subject, Uuid::new_v4()).unwrap();
        assert!(verify_ticket(&ticket, EXEC_PURPOSE, subject).is_ok());
        assert!(verify_ticket(&ticket, EXEC_PURPOSE, subject).is_err());
    }

    #[test]
    fn sessions_and_tickets_are_not_interchangeable() {
        std::env::set_var("JWT_SECRET", "t".repeat(MIN_JWT_SECRET_BYTES));
        let user_id = Uuid::new_v4();
        let session = create_jwt(user_id, "user".to_string()).unwrap();
        let ticket = create_ticket(EXEC_PURPOSE, user_id, user_id).unwrap();
        assert!(verify_jwt(&session).is_ok());
        assert!(verify_ticket(&session, EXEC_PURPOSE, user_id).is_err());
        assert!(verify_jwt(&ticket).is_err());
        assert!(verify_ticket(&ticket, EXEC_PURPOSE, user_id).is_ok());
    }

    #[test]
    fn ingress_session_is_bound_to_its_host() {
        std::env::set_var("JWT_SECRET", "t".repeat(MIN_JWT_SECRET_BYTES));
        let user_id = Uuid::new_v4();
        let token = create_ingress_session(user_id, "app.example.com").unwrap();
        assert_eq!(
            verify_ingress_session(&token, "app.example.com")
                .unwrap()
                .user_id,
            user_id
        );
        assert!(verify_ingress_session(&token, "other.example.com").is_err());
        assert!(verify_jwt(&token).is_err());
    }

    fn keys(signing: char, accepted: Option<char>) -> JwtKeys {
        let secret = |fill: char| fill.to_string().repeat(MIN_JWT_SECRET_BYTES);
        JwtKeys::parse(Some(secret(signing)), accepted.map(secret)).unwrap()
    }

    fn accepts(keys: &JwtKeys, token: &str) -> bool {
        keys.verify::<Claims>(token, SESSION_AUDIENCE).is_ok()
    }

    #[test]
    fn every_rotation_step_accepts_the_tokens_of_its_neighbours() {
        let steps = [
            keys('a', None),
            keys('a', Some('b')),
            keys('b', Some('a')),
            keys('b', None),
        ];
        let claims = Claims::new(Uuid::new_v4(), "user".to_string());
        for pair in steps.windows(2) {
            assert!(accepts(&pair[0], &pair[1].sign(&claims).unwrap()));
            assert!(accepts(&pair[1], &pair[0].sign(&claims).unwrap()));
        }
        assert!(!accepts(&steps[3], &steps[0].sign(&claims).unwrap()));
    }

    #[test]
    fn tokens_without_a_key_id_are_checked_against_every_accepted_secret() {
        let claims = Claims::new(Uuid::new_v4(), "user".to_string());
        let secret = "a".repeat(MIN_JWT_SECRET_BYTES);
        let key = EncodingKey::from_secret(secret.as_ref()).unwrap();
        let token = encode(&Header::default(), &claims, &key).unwrap();
        assert!(accepts(&keys('b', Some('a')), &token));
        assert!(!accepts(&keys('b', None), &token));
    }

    #[test]
    fn an_empty_accepted_secret_counts_as_absent() {
        let secret = "a".repeat(MIN_JWT_SECRET_BYTES);
        let keys = JwtKeys::parse(Some(secret.clone()), Some(String::new())).unwrap();
        assert!(keys.accepted.is_none());
        assert_eq!(
            JwtKeys::parse(Some(secret), Some("short".to_string())).unwrap_err(),
            JwtSecretError::TooShort
        );
    }

    #[test]
    fn missing_secret_is_rejected() {
        assert_eq!(parse_jwt_secret(None), Err(JwtSecretError::Missing));
    }

    #[test]
    fn short_secret_is_rejected() {
        let short = "a".repeat(MIN_JWT_SECRET_BYTES - 1);
        assert_eq!(parse_jwt_secret(Some(short)), Err(JwtSecretError::TooShort));
    }

    #[test]
    fn secret_of_minimum_length_is_accepted() {
        let secret = "a".repeat(MIN_JWT_SECRET_BYTES);
        assert_eq!(parse_jwt_secret(Some(secret.clone())), Ok(secret));
    }
}
