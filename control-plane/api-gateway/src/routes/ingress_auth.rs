use axum::{
    extract::{Query, State},
    http::{header, request::Parts, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::get,
    Router,
};
use cookie::{Cookie, SameSite};
use entity::entities::ingress_routes;
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};
use serde::Deserialize;
use uuid::Uuid;

use crate::{
    auth::{
        jwt::{
            create_ingress_session, create_ticket, verify_ingress_session, verify_ticket,
            INGRESS_AUTH_PURPOSE, INGRESS_SESSION_SECONDS,
        },
        middleware::{authenticate, cookie_value},
    },
    ingress_sync::AUTH_PATH_PREFIX,
    oidc::public_origin,
    AppState,
};

const SESSION_COOKIE: &str = "csfx_ingress";

#[derive(Debug, Deserialize)]
struct AuthorizeQuery {
    host: String,
    next: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CallbackQuery {
    route: Uuid,
    token: String,
    next: Option<String>,
}

pub fn ingress_auth_routes() -> Router<AppState> {
    Router::new()
        .route("/ingress-auth/verify", get(verify))
        .route("/ingress-auth/authorize", get(authorize))
        .route("/ingress-auth/callback", get(callback))
}

fn forwarded(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(|value| value.split(',').next().unwrap_or_default().trim())
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn encode(value: &str) -> String {
    utf8_percent_encode(value, NON_ALPHANUMERIC).to_string()
}

fn safe_next_path(value: Option<&str>) -> &str {
    value
        .filter(|path| path.starts_with('/') && !path.starts_with("//") && !path.contains('\\'))
        .unwrap_or("/")
}

fn authorize_path(host: &str, next: &str) -> String {
    format!(
        "/api/ingress-auth/authorize?host={}&next={}",
        encode(host),
        encode(next)
    )
}

pub(crate) fn has_ingress_session(headers: &HeaderMap, host: &str) -> bool {
    cookie_value(headers, SESSION_COOKIE)
        .is_some_and(|token| verify_ingress_session(token, host).is_ok())
}

async fn verify(headers: HeaderMap) -> Response {
    let Some(host) = forwarded(&headers, "x-forwarded-host") else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if has_ingress_session(&headers, &host) {
        return StatusCode::OK.into_response();
    }
    let next = forwarded(&headers, "x-forwarded-uri");
    let target = authorize_path(&host, safe_next_path(next.as_deref()));
    Redirect::to(&format!("{}{target}", public_origin(&HeaderMap::new()))).into_response()
}

async fn find_protected_route(
    state: &AppState,
    host: &str,
) -> Result<Option<ingress_routes::Model>, StatusCode> {
    ingress_routes::Entity::find()
        .filter(ingress_routes::Column::Hostname.eq(host.to_ascii_lowercase()))
        .filter(ingress_routes::Column::AuthRequired.eq(true))
        .one(&state.db_conn)
        .await
        .map_err(|error| {
            tracing::error!(error = %error, "ingress auth route lookup failed");
            StatusCode::INTERNAL_SERVER_ERROR
        })
}

async fn authorize(
    State(state): State<AppState>,
    Query(query): Query<AuthorizeQuery>,
    parts: Parts,
) -> Result<Redirect, StatusCode> {
    let route = find_protected_route(&state, &query.host)
        .await?
        .ok_or(StatusCode::NOT_FOUND)?;
    let next = safe_next_path(query.next.as_deref());
    let origin = public_origin(&parts.headers);
    let Ok(claims) = authenticate(&parts, &state).await else {
        let login = format!(
            "{origin}/login?next={}",
            encode(&authorize_path(&route.hostname, next))
        );
        return Ok(Redirect::to(&login));
    };
    let token = create_ticket(INGRESS_AUTH_PURPOSE, route.id, claims.user_id)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Redirect::to(&format!(
        "https://{}{AUTH_PATH_PREFIX}callback?route={}&token={}&next={}",
        route.hostname,
        route.id,
        encode(&token),
        encode(next)
    )))
}

fn session_cookie(token: String) -> Result<HeaderValue, StatusCode> {
    let cookie = Cookie::build((SESSION_COOKIE, token))
        .path("/")
        .http_only(true)
        .secure(true)
        .same_site(SameSite::Lax)
        .max_age(cookie::time::Duration::seconds(INGRESS_SESSION_SECONDS))
        .build();
    HeaderValue::from_str(&cookie.to_string()).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

async fn callback(
    State(state): State<AppState>,
    Query(query): Query<CallbackQuery>,
    headers: HeaderMap,
) -> Result<Response, StatusCode> {
    let ticket = verify_ticket(&query.token, INGRESS_AUTH_PURPOSE, query.route)
        .map_err(|_| StatusCode::UNAUTHORIZED)?;
    let host = forwarded(&headers, "x-forwarded-host").ok_or(StatusCode::BAD_REQUEST)?;
    let route = find_protected_route(&state, &host)
        .await?
        .filter(|route| route.id == query.route)
        .ok_or(StatusCode::UNAUTHORIZED)?;
    let session = create_ingress_session(ticket.user_id, &route.hostname)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let cookie = session_cookie(session)?;
    let next = safe_next_path(query.next.as_deref());
    Ok(([(header::SET_COOKIE, cookie)], Redirect::to(next)).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_path_must_stay_on_the_host() {
        assert_eq!(safe_next_path(Some("/a?b=1")), "/a?b=1");
        for value in [
            Some("//evil.com"),
            Some("https://evil.com"),
            Some("/\\evil"),
            None,
        ] {
            assert_eq!(safe_next_path(value), "/");
        }
    }
}
