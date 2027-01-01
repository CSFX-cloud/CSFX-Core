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

pub async fn hash_password(password: &str) -> CryptoResult<String> {
    let password = password.to_string();
    Ok(spawn_blocking(move || {
        Argon2::default()
            .hash_password(password.as_bytes())
            .map(|hashed| hashed.to_string())
    })
    .await??)
}

pub fn is_legacy_hash(hashed: &str) -> bool {
    !hashed.starts_with(ARGON2ID_PREFIX)
}

pub async fn verify_password(
    password: &str,
    legacy_salt: &str,
    hashed: &str,
) -> CryptoResult<bool> {
    let hashed = hashed.to_string();
    if is_legacy_hash(&hashed) {
        let salted_password = format!("{password}{legacy_salt}");
        return Ok(spawn_blocking(move || verify(salted_password, &hashed)).await??);
    }
    let password = password.to_string();
    spawn_blocking(move || verify_argon2(&password, &hashed)).await?
}

fn verify_argon2(password: &str, hashed: &str) -> CryptoResult<bool> {
    let parsed = PasswordHash::new(hashed).map_err(password_hash::Error::from)?;
    match Argon2::default().verify_password(password.as_bytes(), &parsed) {
        Ok(()) => Ok(true),
        Err(password_hash::Error::PasswordInvalid) => Ok(false),
        Err(error) => Err(error.into()),
    }
}
