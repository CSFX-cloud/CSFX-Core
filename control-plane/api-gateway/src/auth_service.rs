use chrono::{DateTime, Duration, Utc};
use entity::{invalid_jwt, user, InvalidJwt, User};
use sea_orm::{
    sea_query::Expr, ActiveModelTrait, ActiveValue, ColumnTrait, DatabaseConnection, EntityTrait,
    QueryFilter, Set,
};
use thiserror::Error;
use totp_rs::{Algorithm, Secret, TOTP};
use tracing::warn;
use uuid::Uuid;

use crate::auth::{
    crypto::{hash_password, is_legacy_hash, verify_password, CryptoError},
    jwt::{create_jwt, TOKEN_LIFETIME_HOURS},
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
}

pub type AuthResult<T> = Result<T, AuthError>;

pub const SESSION_CUTOFF_PREFIX: &str = "user-cutoff:";

pub fn session_cutoff_token(user_id: Uuid, cutoff: i64) -> String {
    format!("{SESSION_CUTOFF_PREFIX}{user_id}:{cutoff}")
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
        password: String,
        two_factor_code: Option<String>,
    ) -> AuthResult<(String, bool, bool)> {
        // Find user
        let user = User::find()
            .filter(user::Column::Name.eq(&username))
            .one(&self.db)
            .await?
            .ok_or(AuthError::UserNotFound)?;

        if user.auth_source != "local" {
            return Err(AuthError::InvalidCredentials);
        }

        if !verify_password(&password, &user.salt, &user.password).await? {
            warn!(username = %username, "failed login attempt");
            return Err(AuthError::InvalidCredentials);
        }

        // Check if 2FA is enabled
        if user.two_factor_enabled {
            if let Some(code) = two_factor_code {
                if !self.verify_2fa_code(&user, &code)? {
                    return Err(AuthError::InvalidTwoFactorCode);
                }
            } else {
                return Err(AuthError::TwoFactorRequired);
            }
        }

        if is_legacy_hash(&user.password) {
            self.upgrade_password_hash(&user, &password).await?;
        }

        // Create JWT token
        let token = create_jwt(user.id, user.name)?;
        Ok((token, user.two_factor_enabled, user.force_password_change))
    }

    async fn upgrade_password_hash(&self, user: &user::Model, password: &str) -> AuthResult<()> {
        let hashed_password = hash_password(password).await?;
        User::update_many()
            .col_expr(user::Column::Password, Expr::value(hashed_password))
            .col_expr(user::Column::Salt, Expr::value(""))
            .filter(user::Column::Id.eq(user.id))
            .filter(user::Column::Password.eq(&user.password))
            .exec(&self.db)
            .await?;
        Ok(())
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

    // 2FA Methods
    pub async fn generate_2fa_secret(
        &self,
        user_id: Uuid,
        password: String,
    ) -> AuthResult<(String, String)> {
        let user = self.get_user_by_id(user_id).await?;
        self.verify_current_password(&user, &password).await?;

        // Generate a new TOTP secret using raw bytes
        let secret_bytes: Vec<u8> = (0..20).map(|_| rand::random::<u8>()).collect();
        let secret = Secret::Raw(secret_bytes);

        let totp = TOTP::new(
            Algorithm::SHA1,
            6,
            1,
            30,
            secret.to_bytes().unwrap(),
            Some("CSFX-Core".to_string()),
            user.name.clone(),
        )
        .unwrap();

        let secret_string = secret.to_encoded().to_string();
        let qr_code_url = totp.get_qr_base64().unwrap();

        // Store the secret in the database but don't enable 2FA yet
        let mut user_active: user::ActiveModel = user.into();
        user_active.two_factor_secret = Set(Some(secret_string.clone()));
        user_active.update(&self.db).await?;

        Ok((secret_string, qr_code_url))
    }

    pub async fn enable_2fa(&self, user_id: Uuid, code: String) -> AuthResult<()> {
        let user = self.get_user_by_id(user_id).await?;

        if user.two_factor_secret.is_none() {
            return Err(AuthError::InvalidTwoFactorCode);
        }

        // Verify the code before enabling
        if !self.verify_2fa_code(&user, &code)? {
            return Err(AuthError::InvalidTwoFactorCode);
        }

        // Enable 2FA
        let mut user_active: user::ActiveModel = user.into();
        user_active.two_factor_enabled = Set(true);
        user_active.update(&self.db).await?;

        Ok(())
    }

    pub async fn disable_2fa(&self, user_id: Uuid, code: String) -> AuthResult<()> {
        let user = self.get_user_by_id(user_id).await?;

        if !user.two_factor_enabled {
            return Ok(());
        }

        // Verify the code before disabling
        if !self.verify_2fa_code(&user, &code)? {
            return Err(AuthError::InvalidTwoFactorCode);
        }

        // Disable 2FA and remove secret
        let mut user_active: user::ActiveModel = user.into();
        user_active.two_factor_enabled = Set(false);
        user_active.two_factor_secret = Set(None);
        user_active.update(&self.db).await?;

        Ok(())
    }

    pub fn verify_2fa_code(&self, user: &user::Model, code: &str) -> AuthResult<bool> {
        if let Some(secret) = &user.two_factor_secret {
            let totp = TOTP::new(
                Algorithm::SHA1,
                6,
                1,
                30,
                Secret::Encoded(secret.clone()).to_bytes().unwrap(),
                Some("CSFX-Core".to_string()),
                user.name.clone(),
            )
            .unwrap();

            Ok(totp.check_current(code).unwrap_or(false))
        } else {
            Ok(false)
        }
    }

    // Password and Email Management
    async fn verify_current_password(&self, user: &user::Model, password: &str) -> AuthResult<()> {
        if password.is_empty() {
            return Err(AuthError::InvalidCredentials);
        }
        if !verify_password(password, &user.salt, &user.password).await? {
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
        old_password: String,
        new_password: String,
    ) -> AuthResult<String> {
        let user = self.get_user_by_id(user_id).await?;

        if !user.force_password_change {
            self.verify_current_password(&user, &old_password).await?;
        }

        let hashed_password = hash_password(&new_password).await?;

        let username = user.name.clone();
        let mut user_active: user::ActiveModel = user.into();
        user_active.password = Set(hashed_password);
        user_active.salt = Set(String::new());
        user_active.force_password_change = Set(false);
        user_active.update(&self.db).await?;

        self.revoke_user_sessions(user_id).await?;
        Ok(create_jwt(user_id, username)?)
    }

    pub async fn change_email(
        &self,
        user_id: Uuid,
        new_email: String,
        password: String,
    ) -> AuthResult<()> {
        let user = self.get_user_by_id(user_id).await?;
        self.verify_current_password(&user, &password).await?;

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
