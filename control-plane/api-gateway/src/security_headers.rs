use axum::{
    extract::Request,
    http::{
        header::{HeaderName, CONTENT_SECURITY_POLICY},
        HeaderValue,
    },
    middleware::Next,
    response::Response,
};
use serde_json::{json, Value};
use std::sync::LazyLock;

const HSTS_MAX_AGE_SECONDS: u32 = 31_536_000;
const INCLUDE_SUBDOMAINS_VARIABLE: &str = "CSFX_HSTS_INCLUDE_SUBDOMAINS";
const PRELOAD_VARIABLE: &str = "CSFX_HSTS_PRELOAD";
const HSTS_HEADER: HeaderName = HeaderName::from_static("strict-transport-security");

static HSTS_VALUE: LazyLock<HeaderValue> = LazyLock::new(|| Hsts::from_env().header_value());

#[derive(Debug, Clone, Copy, Default)]
pub struct Hsts {
    pub include_subdomains: bool,
    pub preload: bool,
}

impl Hsts {
    pub fn from_env() -> Self {
        let enabled = |name| std::env::var(name).is_ok_and(|value| value == "true");
        Self {
            include_subdomains: enabled(INCLUDE_SUBDOMAINS_VARIABLE),
            preload: enabled(PRELOAD_VARIABLE),
        }
    }

    fn header_value(self) -> HeaderValue {
        let mut value = format!("max-age={HSTS_MAX_AGE_SECONDS}");
        if self.include_subdomains {
            value.push_str("; includeSubDomains");
        }
        if self.preload {
            value.push_str("; preload");
        }
        HeaderValue::from_str(&value).expect("hsts value is ascii")
    }

    pub fn traefik_middleware(self) -> Value {
        json!({
            "headers": {
                "stsSeconds": HSTS_MAX_AGE_SECONDS,
                "stsIncludeSubdomains": self.include_subdomains,
                "stsPreload": self.preload
            }
        })
    }
}

const UNTRUSTED_CONTENT_POLICY: HeaderValue = HeaderValue::from_static(
    "sandbox; default-src 'none'; style-src 'unsafe-inline'; img-src data:; font-src data:",
);

#[derive(Debug, Clone, Copy)]
enum ContentOrigin {
    Untrusted,
    Dashboard,
}

const HEADERS: [(&str, &str); 5] = [
    (
        "content-security-policy",
        "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; connect-src 'self' ws: wss:; object-src 'none'; base-uri 'self'; form-action 'self'; frame-ancestors 'none'",
    ),
    ("x-frame-options", "DENY"),
    ("x-content-type-options", "nosniff"),
    ("referrer-policy", "no-referrer"),
    ("permissions-policy", "camera=(), microphone=(), geolocation=()"),
];

pub async fn mark_untrusted(mut response: Response) -> Response {
    response.extensions_mut().insert(ContentOrigin::Untrusted);
    response
}

pub fn mark_dashboard(response: &mut Response) {
    response.extensions_mut().insert(ContentOrigin::Dashboard);
}

fn content_policy(response: &Response) -> Option<HeaderValue> {
    match response.extensions().get::<ContentOrigin>()? {
        ContentOrigin::Untrusted => Some(UNTRUSTED_CONTENT_POLICY),
        ContentOrigin::Dashboard => response.headers().get(CONTENT_SECURITY_POLICY).cloned(),
    }
}

pub async fn apply(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    let policy = content_policy(&response);
    let headers = response.headers_mut();
    for (name, value) in HEADERS {
        headers.insert(
            HeaderName::from_static(name),
            HeaderValue::from_static(value),
        );
    }
    if let Some(policy) = policy {
        headers.insert(CONTENT_SECURITY_POLICY, policy);
    }
    headers.insert(HSTS_HEADER, HSTS_VALUE.clone());
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::Body,
        middleware::{from_fn, map_response},
        routing::get,
        Router,
    };
    use tower::ServiceExt;

    #[tokio::test]
    async fn every_response_carries_the_security_headers() {
        let app = Router::new()
            .route("/", get(|| async { "ok" }))
            .layer(from_fn(apply));
        let response = app
            .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
            .await
            .unwrap();
        for (name, value) in HEADERS {
            assert_eq!(response.headers()[name], value);
        }
        assert!(response.headers().contains_key(HSTS_HEADER));
    }

    #[tokio::test]
    async fn untrusted_content_is_sandboxed_even_with_its_own_policy() {
        let upstream = || async { ([(CONTENT_SECURITY_POLICY, "script-src *")], "ok") };
        let app = Router::new()
            .route("/", get(upstream))
            .layer(map_response(mark_untrusted))
            .layer(from_fn(apply));
        let response = app
            .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
            .await
            .unwrap();
        let policies: Vec<_> = response
            .headers()
            .get_all(CONTENT_SECURITY_POLICY)
            .iter()
            .collect();
        assert_eq!(policies, [UNTRUSTED_CONTENT_POLICY]);
        assert_eq!(response.headers()["x-content-type-options"], "nosniff");
    }

    async fn policy_of(router: Router) -> HeaderValue {
        let request = Request::builder().uri("/").body(Body::empty()).unwrap();
        let response = router.layer(from_fn(apply)).oneshot(request).await.unwrap();
        response.headers()[CONTENT_SECURITY_POLICY].clone()
    }

    #[tokio::test]
    async fn only_the_dashboard_keeps_its_own_policy() {
        const NONCE_POLICY: &str = "script-src 'self' 'nonce-abc'";
        let own_policy = || async { ([(CONTENT_SECURITY_POLICY, NONCE_POLICY)], "ok") };
        let dashboard = |mut response: Response| async move {
            mark_dashboard(&mut response);
            response
        };
        let page = Router::new().route("/", get(own_policy));
        let bare = Router::new().route("/", get(|| async { "ok" }));

        assert_eq!(policy_of(page.clone()).await, HEADERS[0].1);
        assert_eq!(
            policy_of(page.layer(map_response(dashboard))).await,
            NONCE_POLICY
        );
        assert_eq!(
            policy_of(bare.layer(map_response(dashboard))).await,
            HEADERS[0].1
        );
    }

    #[test]
    fn hsts_covers_subdomains_and_preload_only_on_opt_in() {
        assert_eq!(Hsts::default().header_value(), "max-age=31536000");
        let strict = Hsts {
            include_subdomains: true,
            preload: true,
        };
        assert_eq!(
            strict.header_value(),
            "max-age=31536000; includeSubDomains; preload"
        );
    }
}
