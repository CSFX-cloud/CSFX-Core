use argon2::{
    password_hash::{self, phc::PasswordHash, PasswordHasher, PasswordVerifier},
    Argon2,
};
use bcrypt::verify;
use thiserror::Error;
use tokio::task::{spawn_blocking, JoinError};

const ARGON2ID_PREFIX: &str = "$argon2id$";

#[derive(Error, Debug)]
pub enum CryptoError {
    #[error("Bcrypt error: {0}")]
    BcryptError(#[from] bcrypt::BcryptError),
    #[error("Password hash error: {0}")]
    PasswordHashError(#[from] password_hash::Error),
    #[error("Blocking task failed: {0}")]
    JoinError(#[from] JoinError),
}

pub type CryptoResult<T> = Result<T, CryptoError>;

pub fn hash_secret(secret: &str) -> CryptoResult<String> {
    Ok(Argon2::default()
        .hash_password(secret.as_bytes())?
        .to_string())
}

pub fn verify_secret(candidate: &str, hashed: &str) -> CryptoResult<bool> {
    if is_legacy_hash(hashed) {
        return Ok(verify(candidate, hashed)?);
    }
    let parsed = PasswordHash::new(hashed).map_err(password_hash::Error::from)?;
    match Argon2::default().verify_password(candidate.as_bytes(), &parsed) {
        Ok(()) => Ok(true),
        Err(password_hash::Error::PasswordInvalid) => Ok(false),
        Err(error) => Err(error.into()),
    }
}

pub fn is_legacy_hash(hashed: &str) -> bool {
    !hashed.starts_with(ARGON2ID_PREFIX)
}

pub async fn hash_password(password: &str) -> CryptoResult<String> {
    let password = password.to_string();
    spawn_blocking(move || hash_secret(&password)).await?
}

pub async fn verify_password(
    password: &str,
    legacy_salt: &str,
    hashed: &str,
) -> CryptoResult<bool> {
    let hashed = hashed.to_string();
    let candidate = if is_legacy_hash(&hashed) {
        format!("{password}{legacy_salt}")
    } else {
        password.to_string()
    };
    spawn_blocking(move || verify_secret(&candidate, &hashed)).await?
}
