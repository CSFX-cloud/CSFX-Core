use axum::{
    extract::{MatchedPath, Request, State},
    http::{Method, StatusCode},
    middleware::{from_fn_with_state, Next},
    response::{IntoResponse, Response},
    Router,
};

use super::authorized_caller;

pub const API_GATEWAY: &str = "api-gateway";
pub const FAILOVER_CONTROLLER: &str = "failover-controller";
pub const REGISTRY: &str = "registry";
pub const SCHEDULER: &str = "scheduler";
pub const SITE_BUILDER: &str = "site-builder";

const HEALTH_PATH: &str = "/health";

pub type RouteCallers = (Method, &'static str, &'static [&'static str]);

#[derive(Clone, Debug)]
pub struct Caller(pub String);

pub fn restrict<S>(router: Router<S>, routes: &'static [RouteCallers]) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    router.layer(from_fn_with_state(routes, require_allowed_caller))
}

fn allows(routes: &[RouteCallers], method: &Method, path: &str, caller: &str) -> bool {
    let method = if method == Method::HEAD {
        &Method::GET
    } else {
        method
    };
    routes.iter().any(|(allowed_method, route, callers)| {
        allowed_method == method && *route == path && callers.contains(&caller)
    })
}

async fn require_allowed_caller(
    State(routes): State<&'static [RouteCallers]>,
    mut request: Request,
    next: Next,
) -> Response {
    let path = request.uri().path().to_string();
    if path == HEALTH_PATH {
        return next.run(request).await;
    }
    let Some(caller) = authorized_caller(request.headers()) else {
        tracing::warn!(path = %path, "rejected service request without valid service token");
        return StatusCode::FORBIDDEN.into_response();
    };
    let allowed = request
        .extensions()
        .get::<MatchedPath>()
        .is_some_and(|route| allows(routes, request.method(), route.as_str(), &caller));
    if !allowed {
        tracing::warn!(caller = %caller, method = %request.method(), path = %path, "rejected service request from a caller not allowed on this route");
        return StatusCode::FORBIDDEN.into_response();
    }
    request.extensions_mut().insert(Caller(caller));
    next.run(request).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::internal_auth::{development_token, INTERNAL_TOKEN_ENV, INTERNAL_TOKEN_HEADER};
    use axum::{body::Body, routing::get, Extension};
    use tower::ServiceExt;

    const ROUTES: &[RouteCallers] = &[(Method::GET, "/data/{id}", &[API_GATEWAY])];

    async fn caller_name(Extension(Caller(name)): Extension<Caller>) -> String {
        name
    }

    async fn status(method: Method, path: &str, token: Option<&str>) -> StatusCode {
        let router = Router::new()
            .route("/health", get(|| async { "ok" }))
            .route("/data/{id}", get(caller_name).delete(caller_name))
            .route("/unlisted", get(caller_name));
        let mut request = axum::http::Request::builder().method(method).uri(path);
        if let Some(token) = token {
            request = request.header(INTERNAL_TOKEN_HEADER, token);
        }
        restrict(router, ROUTES)
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap()
            .status()
    }

    #[tokio::test]
    async fn only_listed_callers_reach_a_route_and_everything_else_is_denied() {
        unsafe { std::env::set_var(INTERNAL_TOKEN_ENV, "access-token") };
        let gateway = development_token(API_GATEWAY).unwrap();
        let builder = development_token(SITE_BUILDER).unwrap();
        let cases = [
            (Method::GET, "/health", None, StatusCode::OK),
            (Method::GET, "/data/1", None, StatusCode::FORBIDDEN),
            (
                Method::GET,
                "/data/1",
                Some("access-token"),
                StatusCode::FORBIDDEN,
            ),
            (
                Method::GET,
                "/data/1",
                Some(gateway.as_str()),
                StatusCode::OK,
            ),
            (
                Method::GET,
                "/data/1",
                Some(builder.as_str()),
                StatusCode::FORBIDDEN,
            ),
            (
                Method::DELETE,
                "/data/1",
                Some(gateway.as_str()),
                StatusCode::FORBIDDEN,
            ),
            (
                Method::GET,
                "/unlisted",
                Some(gateway.as_str()),
                StatusCode::FORBIDDEN,
            ),
            (
                Method::GET,
                "/absent",
                Some(gateway.as_str()),
                StatusCode::FORBIDDEN,
            ),
        ];
        for (method, path, token, expected) in cases {
            assert_eq!(
                status(method.clone(), path, token).await,
                expected,
                "{method} {path} {token:?}"
            );
        }
    }
}
