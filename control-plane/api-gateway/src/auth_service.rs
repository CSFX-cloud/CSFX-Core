use chrono::{DateTime, Duration, Utc};
use entity::{
    invalid_jwt, key, user, user_recovery_codes, InvalidJwt, Key, User, UserRecoveryCodes,
};
use sea_orm::{
    sea_query::{Expr, OnConflict},
    ActiveModelTrait, ActiveValue, ColumnTrait, Condition, DatabaseConnection, DbErr, EntityTrait,
    QueryFilter, Set, TransactionTrait,
};
use shared::env_secrets::{self, EnvSecretError};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, RwLock};
use thiserror::Error;
use tracing::warn;
use uuid::Uuid;

use crate::auth::{
    attempts,
    crypto::{
        decrypt_password, generate_salt, hash_password, verify_password, CryptoError, RsaKeyPair,
        UNKNOWN_USER_HASH,
    },
    jwt::{create_jwt, TOKEN_LIFETIME_HOURS},
    two_factor,
};
use crate::cache_sync;

#[derive(Debug, Error)]
pub enum AuthError {
    #[error("Database error: {0}")]
    DatabaseError(#[from] sea_orm::DbErr),
    #[error("Crypto error: {0}")]
    CryptoError(#[from] CryptoError),
    #[error("JWT error: {0}")]
    JwtError(#[from] jsonwebtoken::errors::Error),
    #[error("User not found")]
    UserNotFound,
    #[error("Invalid credentials")]
    InvalidCredentials,
    #[error("User already exists")]
    UserAlreadyExists,
    #[error("2FA required")]
    TwoFactorRequired,
    #[error("Invalid 2FA code")]
    InvalidTwoFactorCode,
    #[error("2FA is already enabled")]
    TwoFactorAlreadyEnabled,
    #[error("2FA secret error: {0}")]
    TwoFactorSecret(String),
    #[error("2FA secret error: {0}")]
    SecretStorage(#[from] EnvSecretError),
}

pub type AuthResult<T> = Result<T, AuthError>;

pub const SESSION_CUTOFF_PREFIX: &str = "user-cutoff:";

pub fn session_cutoff_token(user_id: Uuid, cutoff: i64) -> String {
    format!("{SESSION_CUTOFF_PREFIX}{user_id}:{cutoff}")
}

static KEY_CACHE: LazyLock<RwLock<HashMap<String, Arc<RsaKeyPair>>>> =
    LazyLock::new(Default::default);

fn cached_key(key_name: &str) -> Option<Arc<RsaKeyPair>> {
    KEY_CACHE.read().ok()?.get(key_name).cloned()
}

fn cache_key(key_name: &str, key_pair: Arc<RsaKeyPair>) -> Arc<RsaKeyPair> {
    match KEY_CACHE.write() {
        Ok(mut cache) => Arc::clone(cache.entry(key_name.to_string()).or_insert(key_pair)),
        Err(_) => key_pair,
    }
}

#[derive(Clone)]
pub struct AuthService {
    db: DatabaseConnection,
}

impl AuthService {
    pub fn new(db: DatabaseConnection) -> Self {
        Self { db }
    }

    pub async fn login_user(
        &self,
        username: String,
        encrypted_password: String,
        two_factor_code: Option<String>,
    ) -> AuthResult<(String, bool, bool)> {
        let user = User::find()
            .filter(user::Column::Name.eq(&username))
            .one(&self.db)
            .await?
            .filter(|user| user.auth_source == "local");

        let password = self.decrypt_client_password(&encrypted_password).await?;
        let user = match (self.check_password(user.as_ref(), &password).await?, user) {
            (true, Some(user)) => user,
            _ => {
                warn!(username = %username, "failed login attempt");
                return Err(AuthError::InvalidCredentials);
            }
        };

        if user.two_factor_enabled {
            // The CLI sends an empty code when it does not have one yet.
            let code = two_factor_code
                .filter(|code| !code.is_empty())
                .ok_or(AuthError::TwoFactorRequired)?;
            if !self.verify_2fa_code(&user, &code).await? {
                return Err(AuthError::InvalidTwoFactorCode);
            }
        } else {
            attempts::reset(&self.db, user.id).await?;
        }

        // Create JWT token
        let token = create_jwt(user.id, user.name)?;
        Ok((token, user.two_factor_enabled, user.force_password_change))
    }

    pub async fn logout_user(&self, jti: Uuid, exp: DateTime<Utc>) -> AuthResult<()> {
        let jwt_id = Uuid::new_v4();
        let invalid_jwt = invalid_jwt::ActiveModel {
            id: ActiveValue::Set(jwt_id),
            token: ActiveValue::Set(jti.to_string()),
            exp: ActiveValue::Set(exp.naive_utc()),
        };

        // Insert without retrieving last_insert_id (which doesn't work with UUID PKs in SQLite)
        InvalidJwt::insert(invalid_jwt)
            .exec_without_returning(&self.db)
            .await?;
        cache_sync::invalidate(&self.db).await;
        Ok(())
    }

    pub async fn delete_users(&self, user_ids: &[Uuid]) -> AuthResult<()> {
        if user_ids.is_empty() {
            return Ok(());
        }
        User::delete_many()
            .filter(user::Column::Id.is_in(user_ids.iter().copied()))
            .exec(&self.db)
            .await?;
        cache_sync::invalidate(&self.db).await;
        Ok(())
    }

    pub async fn get_user_by_id(&self, user_id: Uuid) -> AuthResult<user::Model> {
        User::find_by_id(user_id)
            .one(&self.db)
            .await?
            .ok_or(AuthError::UserNotFound)
    }

    pub async fn get_or_create_rsa_key(&self, key_name: &str) -> AuthResult<Arc<RsaKeyPair>> {
        if let Some(cached) = cached_key(key_name) {
            return Ok(cached);
        }
        let stored = match self.find_key(key_name).await? {
            Some(stored) => stored,
            None => self.insert_new_key(key_name).await?,
        };
        let key_pair = Arc::new(RsaKeyPair::from_private_key(&stored.private_key)?);
        Ok(cache_key(key_name, key_pair))
    }

    async fn find_key(&self, key_name: &str) -> AuthResult<Option<key::Model>> {
        Ok(Key::find()
            .filter(key::Column::Name.eq(key_name))
            .one(&self.db)
            .await?)
    }

    async fn insert_new_key(&self, key_name: &str) -> AuthResult<key::Model> {
        let key_pair = RsaKeyPair::generate().await?;
        let new_key = key::ActiveModel {
            id: ActiveValue::Set(Uuid::new_v4()),
            name: ActiveValue::Set(key_name.to_string()),
            private_key: ActiveValue::Set(key_pair.private_key),
        };
        Key::insert(new_key)
            .on_conflict(
                OnConflict::column(key::Column::Name)
                    .do_nothing()
                    .to_owned(),
            )
            .exec_without_returning(&self.db)
            .await?;
        self.find_key(key_name)
            .await?
            .ok_or(AuthError::DatabaseError(DbErr::RecordNotFound(
                key_name.to_string(),
            )))
    }

    pub async fn decrypt_client_password(&self, encrypted_password: &str) -> AuthResult<String> {
        let rsa_key = self.get_or_create_rsa_key("main").await?;
        Ok(decrypt_password(encrypted_password, &rsa_key).await?)
    }

    pub async fn get_public_key(&self, key_name: &str) -> AuthResult<String> {
        let key_pair = self.get_or_create_rsa_key(key_name).await?;
        Ok(key_pair.public_key.clone())
    }

    // 2FA Methods
    pub async fn generate_2fa_secret(
        &self,
        user_id: Uuid,
        encrypted_password: String,
    ) -> AuthResult<(String, String)> {
        let user = self.get_user_by_id(user_id).await?;
        self.verify_current_password(&user, &encrypted_password)
            .await?;

        let (secret, qr_code) =
            two_factor::new_secret(&user.name).map_err(AuthError::TwoFactorSecret)?;
        let sealed = env_secrets::seal_text(&secret, &env_secrets::user_totp(user.id))?;

        // An active second factor can only be replaced after disabling it with a valid code.
        let stored = User::update_many()
            .col_expr(user::Column::TwoFactorSecret, Expr::value(sealed))
            .col_expr(
                user::Column::TwoFactorLastStep,
                Expr::value(Option::<i64>::None),
            )
            .filter(user::Column::Id.eq(user.id))
            .filter(user::Column::TwoFactorEnabled.eq(false))
            .exec(&self.db)
            .await?;
        if stored.rows_affected == 0 {
            return Err(AuthError::TwoFactorAlreadyEnabled);
        }

        Ok((secret, qr_code))
    }

    pub async fn enable_2fa(&self, user_id: Uuid, code: String) -> AuthResult<Vec<String>> {
        let user = self.get_user_by_id(user_id).await?;
        if !self.verify_2fa_code(&user, &code).await? {
            return Err(AuthError::InvalidTwoFactorCode);
        }

        let codes = two_factor::new_recovery_codes();
        let txn = self.db.begin().await?;
        let enabled = User::update_many()
            .col_expr(user::Column::TwoFactorEnabled, Expr::value(true))
            .filter(user::Column::Id.eq(user_id))
            .filter(user::Column::TwoFactorSecret.eq(user.two_factor_secret))
            .exec(&txn)
            .await?;
        if enabled.rows_affected == 0 {
            return Err(AuthError::InvalidTwoFactorCode);
        }
        UserRecoveryCodes::delete_many()
            .filter(user_recovery_codes::Column::UserId.eq(user_id))
            .exec(&txn)
            .await?;
        UserRecoveryCodes::insert_many(codes.iter().map(|code| user_recovery_codes::ActiveModel {
            user_id: Set(user_id),
            code_hash: Set(two_factor::recovery_code_hash(code)),
        }))
        .exec_without_returning(&txn)
        .await?;
        txn.commit().await?;

        Ok(codes)
    }

    pub async fn disable_2fa(&self, user_id: Uuid, code: String) -> AuthResult<()> {
        let user = self.get_user_by_id(user_id).await?;

        if !user.two_factor_enabled {
            return Ok(());
        }

        // Verify the code before disabling
        if !self.verify_2fa_code(&user, &code).await? {
            return Err(AuthError::InvalidTwoFactorCode);
        }

        // Disable 2FA and remove secret
        let txn = self.db.begin().await?;
        let mut user_active: user::ActiveModel = user.into();
        user_active.two_factor_enabled = Set(false);
        user_active.two_factor_secret = Set(None);
        user_active.update(&txn).await?;
        UserRecoveryCodes::delete_many()
            .filter(user_recovery_codes::Column::UserId.eq(user_id))
            .exec(&txn)
            .await?;
        txn.commit().await?;

        Ok(())
    }

    /// Accepts an unused authenticator or recovery code and consumes it.
    pub async fn verify_2fa_code(&self, user: &user::Model, code: &str) -> AuthResult<bool> {
        let Some(stored) = &user.two_factor_secret else {
            return Ok(false);
        };
        if !attempts::reserve(&self.db, user.id).await? {
            warn!(user_id = %user.id, "2FA check refused, account is temporarily locked");
            return Ok(false);
        }
        let accepted = if two_factor::is_totp_code(code) {
            self.consume_totp(user.id, stored, code).await?
        } else {
            self.consume_recovery_code(user.id, code).await?
        };
        if accepted {
            attempts::reset(&self.db, user.id).await?;
        }
        Ok(accepted)
    }

    async fn consume_totp(&self, user_id: Uuid, stored: &str, code: &str) -> AuthResult<bool> {
        let secret = env_secrets::open_text(stored, &env_secrets::user_totp(user_id))?;
        let now = Utc::now().timestamp() as u64;
        let Some(step) =
            two_factor::matching_step(&secret, code, now).map_err(AuthError::TwoFactorSecret)?
        else {
            return Ok(false);
        };
        let consumed = User::update_many()
            .col_expr(user::Column::TwoFactorLastStep, Expr::value(step))
            .filter(user::Column::Id.eq(user_id))
            .filter(
                Condition::any()
                    .add(user::Column::TwoFactorLastStep.is_null())
                    .add(user::Column::TwoFactorLastStep.lt(step)),
            )
            .exec(&self.db)
            .await?;
        Ok(consumed.rows_affected == 1)
    }

    async fn consume_recovery_code(&self, user_id: Uuid, code: &str) -> AuthResult<bool> {
        let hash = two_factor::recovery_code_hash(code);
        let consumed = UserRecoveryCodes::delete_by_id((user_id, hash))
            .exec(&self.db)
            .await?;
        if consumed.rows_affected == 1 {
            warn!(user_id = %user_id, "recovery code used");
        }
        Ok(consumed.rows_affected == 1)
    }

    /// Runs the same steps for a missing user, so the response time does not reveal it.
    async fn check_password(&self, user: Option<&user::Model>, password: &str) -> AuthResult<bool> {
        let unknown_salt = generate_salt();
        let (id, salt, hash) = user.map_or(
            (Uuid::nil(), unknown_salt.as_str(), UNKNOWN_USER_HASH),
            |user| (user.id, &user.salt, &user.password),
        );
        let admitted = attempts::reserve(&self.db, id).await?;
        let valid = verify_password(password, salt, hash).await?;
        if user.is_some() && !admitted {
            warn!(user_id = %id, "password check refused, account is temporarily locked");
        }
        if !(admitted && valid) {
            return Ok(false);
        }
        attempts::release(&self.db, id).await?;
        Ok(true)
    }

    // Password and Email Management
    async fn verify_current_password(
        &self,
        user: &user::Model,
        encrypted_password: &str,
    ) -> AuthResult<()> {
        if encrypted_password.is_empty() {
            return Err(AuthError::InvalidCredentials);
        }
        let password = self.decrypt_client_password(encrypted_password).await?;
        if !self.check_password(Some(user), &password).await? {
            return Err(AuthError::InvalidCredentials);
        }
        Ok(())
    }

    async fn revoke_user_sessions(&self, user_id: Uuid) -> AuthResult<()> {
        let now = Utc::now();
        let marker = invalid_jwt::ActiveModel {
            id: ActiveValue::Set(Uuid::new_v4()),
            token: ActiveValue::Set(session_cutoff_token(user_id, now.timestamp())),
            exp: ActiveValue::Set((now + Duration::hours(TOKEN_LIFETIME_HOURS)).naive_utc()),
        };
        InvalidJwt::insert(marker)
            .exec_without_returning(&self.db)
            .await?;
        cache_sync::invalidate(&self.db).await;
        Ok(())
    }

    pub async fn change_password(
        &self,
        user_id: Uuid,
        old_encrypted_password: String,
        new_encrypted_password: String,
    ) -> AuthResult<String> {
        let user = self.get_user_by_id(user_id).await?;
        let rsa_key = self.get_or_create_rsa_key("main").await?;

        if !user.force_password_change {
            self.verify_current_password(&user, &old_encrypted_password)
                .await?;
        }

        // Hash new password with new salt
        let new_salt = generate_salt();
        let new_password = decrypt_password(&new_encrypted_password, &rsa_key).await?;
        let hashed_password = hash_password(&new_password, &new_salt).await?;

        let username = user.name.clone();
        let mut user_active: user::ActiveModel = user.into();
        user_active.password = Set(hashed_password);
        user_active.salt = Set(new_salt);
        user_active.force_password_change = Set(false);
        user_active.update(&self.db).await?;

        self.revoke_user_sessions(user_id).await?;
        Ok(create_jwt(user_id, username)?)
    }

    pub async fn change_email(
        &self,
        user_id: Uuid,
        new_email: String,
        encrypted_password: String,
    ) -> AuthResult<()> {
        let user = self.get_user_by_id(user_id).await?;
        self.verify_current_password(&user, &encrypted_password)
            .await?;

        // Check if email is already in use
        if let Some(_existing) = User::find()
            .filter(user::Column::Email.eq(&new_email))
            .one(&self.db)
            .await?
        {
            return Err(AuthError::UserAlreadyExists);
        }

        let mut user_active: user::ActiveModel = user.into();
        user_active.email = Set(Some(new_email));
        user_active.update(&self.db).await?;

        Ok(())
    }

    pub async fn change_gravatar_email(
        &self,
        user_id: Uuid,
        gravatar_email: Option<String>,
    ) -> AuthResult<()> {
        let user = self.get_user_by_id(user_id).await?;

        let mut user_active: user::ActiveModel = user.into();
        user_active.gravatar_email = Set(gravatar_email);
        user_active.update(&self.db).await?;

        Ok(())
    }
}

pub async fn seal_legacy_totp(db: &DatabaseConnection) -> AuthResult<u64> {
    let rows = User::find()
        .filter(user::Column::TwoFactorSecret.not_like("enc:v1:%"))
        .all(db)
        .await?;
    let mut sealed = 0;
    for row in rows {
        let Some(plain) = row.two_factor_secret else {
            continue;
        };
        let replacement = env_secrets::seal_text(&plain, &env_secrets::user_totp(row.id))?;
        let applied = User::update_many()
            .col_expr(user::Column::TwoFactorSecret, Expr::value(replacement))
            .filter(user::Column::Id.eq(row.id))
            .filter(user::Column::TwoFactorSecret.eq(plain))
            .exec(db)
            .await?;
        sealed += applied.rows_affected;
    }
    Ok(sealed)
}
