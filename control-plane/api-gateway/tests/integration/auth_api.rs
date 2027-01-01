use axum::http::{Method, StatusCode};
use sea_orm::{ActiveModelTrait, EntityTrait, Set};
use serde_json::json;
use totp_rs::{Algorithm, Secret, TOTP};

use crate::common::{harness, Harness, ACCEPTED_JWT_SECRET, ADMIN_PASSWORD};

async fn stored_user(harness: &Harness, id: uuid::Uuid) -> entity::user::Model {
    entity::User::find_by_id(id)
        .one(&harness.db)
        .await
        .unwrap()
        .unwrap()
}

async fn forget_used_codes(harness: &Harness, id: uuid::Uuid) {
    let mut active: entity::user::ActiveModel = stored_user(harness, id).await.into();
    active.two_factor_last_step = Set(None);
    active.update(&harness.db).await.unwrap();
}

async fn expire_lock(harness: &Harness, id: uuid::Uuid) {
    let mut active: entity::user::ActiveModel = stored_user(harness, id).await.into();
    active.locked_until = Set(Some(
        (chrono::Utc::now() - chrono::Duration::seconds(1)).into(),
    ));
    active.update(&harness.db).await.unwrap();
}

async fn login(harness: &Harness, name: &str, encrypted: &str, code: Option<&str>) -> StatusCode {
    let body = json!({"username": name, "encrypted_password": encrypted, "two_factor_code": code});
    let peer = format!(
        "10.1.{}.{}:4000",
        rand::random::<u8>(),
        rand::random::<u8>()
    );
    harness
        .send_from(&peer, Method::POST, "/api/login", None, Some(body))
        .await
        .0
}

fn token_signed_with(secret: &str, user_id: uuid::Uuid, name: &str, issued_at: i64) -> String {
    let mut claims = api_gateway::auth::jwt::Claims::new(user_id, name.to_string());
    claims.iat = issued_at;
    jsonwebtoken::encode(
        &jsonwebtoken::Header::default(),
        &claims,
        &jsonwebtoken::EncodingKey::from_secret(secret.as_ref()).unwrap(),
    )
    .unwrap()
}

fn token_issued_at(user_id: uuid::Uuid, name: &str, issued_at: i64) -> String {
    token_signed_with(
        api_gateway::auth::jwt::get_jwt_secret(),
        user_id,
        name,
        issued_at,
    )
}

fn current_code(secret: &str, username: &str) -> String {
    TOTP::new(
        Algorithm::SHA1,
        6,
        1,
        30,
        Secret::Encoded(secret.to_string()).to_bytes().unwrap(),
        Some("CSFX-Core".to_string()),
        username.to_string(),
    )
    .unwrap()
    .generate_current()
    .unwrap()
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn public_key_is_served_without_authentication() {
    let harness = harness().await;

    let (status, body) = harness
        .send(Method::GET, "/api/public-key", None, None)
        .await;

    assert_eq!(status, StatusCode::OK);
    assert!(body["public_key"]
        .as_str()
        .unwrap()
        .contains("RSA PUBLIC KEY"));
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn profile_requires_a_valid_token() {
    let harness = harness().await;

    let (status, _) = harness.send(Method::GET, "/api/profile", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let (status, _) = harness
        .send(Method::GET, "/api/profile", Some("garbage"), None)
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let (status, profile) = harness.get("/api/profile").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(profile["username"], harness.admin_name);
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn login_issues_a_session_token() {
    let harness = harness().await;
    let encrypted = harness.encrypted(ADMIN_PASSWORD).await;

    let (status, body) = harness
        .send(
            Method::POST,
            "/api/login",
            None,
            Some(json!({"username": harness.admin_name, "encrypted_password": encrypted})),
        )
        .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["username"], harness.admin_name);
    let token = body["token"].as_str().unwrap();
    let (status, _) = harness
        .send(Method::GET, "/api/validate-session", Some(token), None)
        .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn login_rejects_bad_credentials() {
    let harness = harness().await;
    let wrong = harness.encrypted("not-the-password").await;
    let right = harness.encrypted(ADMIN_PASSWORD).await;

    let (status, _) = harness
        .send(
            Method::POST,
            "/api/login",
            None,
            Some(json!({"username": harness.admin_name, "encrypted_password": wrong})),
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let (status, _) = harness
        .send(
            Method::POST,
            "/api/login",
            None,
            Some(json!({"username": "nobody", "encrypted_password": right})),
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let (status, _) = harness
        .send(
            Method::POST,
            "/api/login",
            None,
            Some(json!({"username": harness.admin_name, "encrypted_password": "###"})),
        )
        .await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn two_factor_lifecycle_gates_login() {
    let harness = harness().await;
    let (id, name, token) = harness.user_with_token().await;
    let call = |method, uri: &'static str, body| {
        harness.send(method, uri, Some(token.as_str()), Some(body))
    };
    let encrypted = harness.encrypted(ADMIN_PASSWORD).await;

    for password in [String::new(), harness.encrypted("wrong-password").await] {
        let (status, _) = call(
            Method::POST,
            "/api/2fa/setup",
            json!({"password": password}),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
    let (status, setup) = call(
        Method::POST,
        "/api/2fa/setup",
        json!({"password": encrypted}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let secret = setup["secret"].as_str().unwrap().to_string();
    assert!(setup["qr_code"].is_string());
    let sealed = stored_user(&harness, id).await.two_factor_secret.unwrap();
    assert!(shared::env_secrets::is_sealed_text(&sealed));

    let (status, _) = call(Method::POST, "/api/2fa/enable", json!({"code": "000000"})).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, enabled) = call(
        Method::POST,
        "/api/2fa/enable",
        json!({"code": current_code(&secret, &name)}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let recovery = enabled["recovery_codes"][0].as_str().unwrap().to_string();

    let (status, _) = call(
        Method::POST,
        "/api/2fa/setup",
        json!({"password": encrypted}),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(
        stored_user(&harness, id).await.two_factor_secret,
        Some(sealed)
    );

    let login = |code: Option<String>| {
        let (harness, name, encrypted) = (&harness, &name, &encrypted);
        async move { login(harness, name, encrypted, code.as_deref()).await }
    };
    assert_eq!(login(None).await, StatusCode::FORBIDDEN);
    assert_eq!(login(Some(String::new())).await, StatusCode::FORBIDDEN);
    assert_eq!(
        login(Some("000000".to_string())).await,
        StatusCode::UNAUTHORIZED
    );
    forget_used_codes(&harness, id).await;
    let code = current_code(&secret, &name);
    assert_eq!(login(Some(code.clone())).await, StatusCode::OK);
    assert_eq!(login(Some(code)).await, StatusCode::UNAUTHORIZED);

    assert_eq!(login(Some(recovery.clone())).await, StatusCode::OK);
    assert_eq!(login(Some(recovery)).await, StatusCode::UNAUTHORIZED);
    forget_used_codes(&harness, id).await;

    let (status, _) = call(Method::POST, "/api/2fa/disable", json!({"code": "000000"})).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = call(
        Method::POST,
        "/api/2fa/disable",
        json!({"code": current_code(&secret, &name)}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(login(None).await, StatusCode::OK);
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn repeated_failures_lock_the_account_with_growing_delay() {
    let harness = harness().await;
    let (id, name, _) = harness.user_with_token().await;
    let right = harness.encrypted(ADMIN_PASSWORD).await;
    let wrong = harness
        .encrypted(&api_gateway::auth::crypto::generate_salt())
        .await;
    let remaining = || async {
        let until = stored_user(&harness, id).await.locked_until?;
        Some((until.to_utc() - chrono::Utc::now()).num_seconds())
    };

    for _ in 0..4 {
        assert_eq!(
            login(&harness, &name, &wrong, None).await,
            StatusCode::UNAUTHORIZED
        );
    }
    assert_eq!(remaining().await, None);
    login(&harness, &name, &wrong, None).await;
    assert!((1..=30).contains(&remaining().await.unwrap()));
    assert_eq!(
        login(&harness, &name, &right, None).await,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(stored_user(&harness, id).await.failed_logins, 5);

    expire_lock(&harness, id).await;
    login(&harness, &name, &wrong, None).await;
    assert!((31..=60).contains(&remaining().await.unwrap()));

    expire_lock(&harness, id).await;
    assert_eq!(login(&harness, &name, &right, None).await, StatusCode::OK);
    let user = stored_user(&harness, id).await;
    assert_eq!((user.failed_logins, user.locked_until), (0, None));
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn parallel_code_guesses_cannot_outrun_the_lock() {
    let harness = harness().await;
    let (id, _, _) = harness.user_with_token().await;
    let guesses = (0..20).map(|_| api_gateway::auth::attempts::reserve(&harness.db, id));
    let admitted = futures_util::future::join_all(guesses)
        .await
        .into_iter()
        .filter(|admitted| *admitted.as_ref().unwrap())
        .count();
    assert_eq!(admitted, 5);
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn legacy_totp_secrets_keep_working_and_get_sealed() {
    let harness = harness().await;
    let (id, name, _) = harness.user_with_token().await;
    let encrypted = harness.encrypted(ADMIN_PASSWORD).await;
    let secret = "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP";
    let mut active: entity::user::ActiveModel = stored_user(&harness, id).await.into();
    active.two_factor_enabled = Set(true);
    active.two_factor_secret = Set(Some(secret.to_string()));
    active.update(&harness.db).await.unwrap();

    let code = current_code(secret, &name);
    assert_eq!(
        login(&harness, &name, &encrypted, Some(&code)).await,
        StatusCode::OK
    );
    api_gateway::auth_service::seal_legacy_totp(&harness.db)
        .await
        .unwrap();
    let sealed = stored_user(&harness, id).await.two_factor_secret.unwrap();
    assert!(shared::env_secrets::is_sealed_text(&sealed));
    forget_used_codes(&harness, id).await;
    let code = current_code(secret, &name);
    assert_eq!(
        login(&harness, &name, &encrypted, Some(&code)).await,
        StatusCode::OK
    );
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn enabling_two_factor_without_setup_is_rejected() {
    let harness = harness().await;
    let (_, _, token) = harness.user_with_token().await;

    let (status, _) = harness
        .send(
            Method::POST,
            "/api/2fa/enable",
            Some(&token),
            Some(json!({"code": "123456"})),
        )
        .await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn sessions_survive_a_rotation_until_their_secret_is_retired() {
    let harness = harness().await;
    let (id, name, _) = harness.user_with_token().await;
    let now = chrono::Utc::now().timestamp();

    for (secret, expected) in [
        (ACCEPTED_JWT_SECRET, StatusCode::OK),
        (
            "integration-retired-0123456789abcdef",
            StatusCode::UNAUTHORIZED,
        ),
    ] {
        let token = token_signed_with(secret, id, &name, now);
        let (status, _) = harness
            .send(Method::GET, "/api/profile", Some(&token), None)
            .await;
        assert_eq!(status, expected);
    }
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn password_change_replaces_credentials() {
    let harness = harness().await;
    let (id, name, token) = harness.user_with_token().await;
    let stale_token = token_issued_at(id, &name, chrono::Utc::now().timestamp() - 60);
    let old = harness.encrypted(ADMIN_PASSWORD).await;
    let new = harness.encrypted("a-brand-new-secret").await;

    let wrong = harness.encrypted("wrong-old-password").await;
    for rejected in [wrong, String::new()] {
        let (status, _) = harness
            .send(
                Method::POST,
                "/api/change-password",
                Some(&token),
                Some(json!({"old_password": rejected, "new_password": new})),
            )
            .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    let (status, changed) = harness
        .send(
            Method::POST,
            "/api/change-password",
            Some(&token),
            Some(json!({"old_password": old, "new_password": new})),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let fresh_token = changed["token"].as_str().unwrap().to_string();

    let login = |encrypted: String| {
        harness.send(
            Method::POST,
            "/api/login",
            None,
            Some(json!({"username": name, "encrypted_password": encrypted})),
        )
    };
    assert_eq!(login(old).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(login(new).await.0, StatusCode::OK);

    let (status, _) = harness
        .send(Method::GET, "/api/profile", Some(&stale_token), None)
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = harness
        .send(Method::GET, "/api/profile", Some(&fresh_token), None)
        .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn email_and_gravatar_updates_are_persisted() {
    let harness = harness().await;
    let (_, _, token) = harness.user_with_token().await;
    let address = format!("{}@csfx.test", uuid::Uuid::new_v4().simple());
    let password = harness.encrypted(ADMIN_PASSWORD).await;

    for rejected in [String::new(), harness.encrypted("wrong-password").await] {
        let (status, _) = harness
            .send(
                Method::POST,
                "/api/change-email",
                Some(&token),
                Some(json!({"new_email": address, "password": rejected})),
            )
            .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    let (status, _) = harness
        .send(
            Method::POST,
            "/api/change-email",
            Some(&token),
            Some(json!({"new_email": address, "password": password})),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = harness
        .send(
            Method::POST,
            "/api/change-email",
            Some(&token),
            Some(json!({"new_email": address, "password": password})),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);

    let (status, _) = harness
        .send(
            Method::POST,
            "/api/change-gravatar-email",
            Some(&token),
            Some(json!({"gravatar_email": "avatar@csfx.test"})),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (_, profile) = harness
        .send(Method::GET, "/api/profile", Some(&token), None)
        .await;
    assert_eq!(profile["email"], address);
    assert_eq!(profile["gravatar_email"], "avatar@csfx.test");
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn logout_succeeds_for_authenticated_user() {
    let harness = harness().await;
    let (_, _, token) = harness.user_with_token().await;

    let (status, body) = harness
        .send(Method::POST, "/api/logout", Some(&token), None)
        .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["message"], "Logged out successfully");
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn logout_revokes_the_token() {
    let harness = harness().await;
    let (_, _, token) = harness.user_with_token().await;

    harness
        .send(Method::POST, "/api/logout", Some(&token), None)
        .await;
    let (status, _) = harness
        .send(Method::GET, "/api/validate-session", Some(&token), None)
        .await;

    assert_eq!(status, StatusCode::UNAUTHORIZED);
}
