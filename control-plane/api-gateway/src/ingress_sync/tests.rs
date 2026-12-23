#[test]
fn edge_address_is_the_ipv4_host_of_the_edge_url() {
    std::env::set_var("CSFX_SITE_EDGE_URL", "http://192.168.105.200:8010");
    assert_eq!(
        super::site_edge_address().as_deref(),
        Some("192.168.105.200")
    );
    assert_eq!(super::site_edge_port(), Some(8010));
    std::env::set_var("CSFX_SITE_EDGE_URL", "http://edge.internal:8010");
    assert_eq!(super::site_edge_address(), None);
    std::env::remove_var("CSFX_SITE_EDGE_URL");
}

use super::*;

const ZONE: &str = "csfx.internal";
const ORIGIN: &str = "https://console.example.com";

fn target(hostname: &str, tls: bool) -> RouteTarget {
    RouteTarget {
        id: Uuid::nil(),
        hostname: hostname.to_string(),
        tls,
        auth_required: false,
        backend: "http://10.100.0.4:30001".to_string(),
    }
}

fn router_name() -> String {
    format!("csfx-{}", Uuid::nil())
}

#[test]
fn site_domains_route_to_the_edge_backend() {
    let domain = site_domains::Model {
        id: Uuid::from_u128(7),
        site_id: Uuid::nil(),
        hostname: "shop.csfx.dev".to_string(),
        kind: "production".to_string(),
        branch: None,
        created_at: chrono::NaiveDateTime::default(),
    };
    let target = domain_target(domain, "http://edge:8008");
    assert_eq!(target.hostname, "shop.csfx.dev");
    assert_eq!(target.backend, "http://edge:8008");
    assert!(target.tls);
}

#[test]
fn node_port_is_looked_up_by_container_port() {
    let ports = json!([
        {"container_port": 80, "protocol": "tcp", "node_port": 30001},
        {"container_port": 5432, "node_port": null},
        {"container_port": 9000}
    ]);
    assert_eq!(node_port_for(&ports, 80), Some(30001));
    assert_eq!(node_port_for(&ports, 5432), None);
    assert_eq!(node_port_for(&ports, 9000), None);
    assert_eq!(node_port_for(&ports, 1), None);
    assert_eq!(node_port_for(&json!(null), 80), None);
}

#[test]
fn plain_route_uses_the_web_entrypoint_only() {
    let config = provider_config(&[target("app.example.com", false)], ZONE, None, ORIGIN);
    let routers = &config["http"]["routers"];
    let router = &routers[router_name()];
    assert_eq!(router["rule"], "Host(`app.example.com`)");
    assert_eq!(router["entryPoints"], json!(["web"]));
    assert!(router.get("tls").is_none());
    assert_eq!(routers.as_object().unwrap().len(), 1);
    assert_eq!(
        config["http"]["services"][router_name()]["loadBalancer"]["servers"][0]["url"],
        "http://10.100.0.4:30001"
    );
}

#[test]
fn remote_tls_route_gets_resolver_and_redirect() {
    let config = provider_config(
        &[target("app.example.com", true)],
        ZONE,
        Some("letsencrypt"),
        ORIGIN,
    );
    let routers = &config["http"]["routers"];
    let router = &routers[router_name()];
    assert_eq!(router["entryPoints"], json!(["websecure"]));
    assert_eq!(router["tls"]["certResolver"], "letsencrypt");
    let redirect = &routers[format!("{}-redirect", router_name())];
    assert_eq!(redirect["entryPoints"], json!(["web"]));
    assert_eq!(redirect["middlewares"], json!(["csfx-redirect-https"]));
    assert_eq!(router["middlewares"], json!(["csfx-hsts"]));
    assert_eq!(
        config["http"]["middlewares"]["csfx-hsts"]["headers"]["stsSeconds"],
        31_536_000
    );
    assert_eq!(
        config["http"]["middlewares"]["csfx-redirect-https"]["redirectScheme"]["permanent"],
        true
    );
}

#[test]
fn protected_route_forwards_auth_and_keeps_a_public_callback() {
    let mut protected = target("app.example.com", true);
    protected.auth_required = true;
    let config = provider_config(&[protected], ZONE, None, ORIGIN);
    let routers = &config["http"]["routers"];
    assert_eq!(
        routers[router_name()]["middlewares"],
        json!(["csfx-hsts", "csfx-auth"])
    );
    let callback = &routers[format!("{}-auth", router_name())];
    assert_eq!(callback["service"], "csfx-auth-gateway");
    assert_eq!(
        callback["middlewares"],
        json!(["csfx-hsts", "csfx-auth-callback"])
    );
    assert!(callback["rule"]
        .as_str()
        .unwrap()
        .contains("PathPrefix(`/.csfx/auth/`)"));
    assert_eq!(
        config["http"]["middlewares"]["csfx-auth"]["forwardAuth"]["address"],
        "https://console.example.com/api/ingress-auth/verify"
    );
}

#[test]
fn zone_tls_route_never_uses_a_cert_resolver() {
    let config = provider_config(
        &[target("web.csfx.internal", true)],
        ZONE,
        Some("letsencrypt"),
        ORIGIN,
    );
    let router = &config["http"]["routers"][router_name()];
    assert_eq!(router["tls"], json!({}));
}

#[test]
fn certificate_names_cover_only_tls_routes_inside_the_zone() {
    let routes = [
        target("web.csfx.internal", true),
        target("web.csfx.internal", true),
        target("plain.csfx.internal", false),
        target("app.example.com", true),
    ];
    assert_eq!(zone_hostnames(&routes, ZONE), vec!["web.csfx.internal"]);
}

#[test]
fn empty_gateway_still_serves_a_valid_document() {
    let config = provider_config(&[], ZONE, None, ORIGIN);
    assert_eq!(config["http"]["routers"], json!({}));
    assert_eq!(config["http"]["services"], json!({}));
}

#[test]
fn diff_puts_changes_and_deletes_only_owned_keys() {
    let mut existing = BTreeMap::new();
    existing.insert(
        "traefik/http/routers/csfx-gone/rule".to_string(),
        "x".to_string(),
    );
    existing.insert(
        "traefik/http/routers/manual/rule".to_string(),
        "keep".to_string(),
    );
    let diff = diff_entries(&existing, &platform_entries());

    assert_eq!(diff.puts.len(), platform_entries().len());
    assert_eq!(
        diff.deletes,
        vec!["traefik/http/routers/csfx-gone/rule".to_string()]
    );
    assert_eq!(
        diff_entries(&platform_entries(), &platform_entries()),
        EntryDiff::default()
    );
}

#[tokio::test]
#[ignore]
async fn sync_roundtrip_against_real_etcd() {
    let endpoint = std::env::var("ETCD_ENDPOINTS").expect("ETCD_ENDPOINTS");
    let mut client = Client::connect([endpoint.as_str()], None).await.unwrap();

    let first = reconcile_once(&mut client).await.unwrap();
    let second = reconcile_once(&mut client).await.unwrap();

    assert!(!first.puts.is_empty());
    assert_eq!(second, EntryDiff::default());
}

fn with_site_edge<T>(value: Option<&str>, check: impl FnOnce() -> T) -> T {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let saved = std::env::var(SITE_EDGE_VARIABLE).ok();
    match value {
        Some(value) => std::env::set_var(SITE_EDGE_VARIABLE, value),
        None => std::env::remove_var(SITE_EDGE_VARIABLE),
    }
    let result = check();
    match saved {
        Some(saved) => std::env::set_var(SITE_EDGE_VARIABLE, saved),
        None => std::env::remove_var(SITE_EDGE_VARIABLE),
    }
    result
}

#[test]
fn site_edge_is_absent_when_unset_or_empty() {
    for value in [None, Some("")] {
        with_site_edge(value, || {
            assert!(site_edge_backend().is_none());
            assert!(site_edge_address().is_none());
            assert!(site_edge_port().is_none());
        });
    }
}

#[test]
fn site_edge_exposes_address_and_port_of_an_ip_backend() {
    with_site_edge(Some("http://10.1.2.3:8080/path"), || {
        assert_eq!(
            site_edge_backend().as_deref(),
            Some("http://10.1.2.3:8080/path")
        );
        assert_eq!(site_edge_address().as_deref(), Some("10.1.2.3"));
        assert_eq!(site_edge_port(), Some(8080));
    });
}

#[test]
fn site_edge_hostnames_have_no_address_and_ports_are_optional() {
    with_site_edge(Some("http://edge.internal:9000"), || {
        assert!(site_edge_address().is_none());
        assert_eq!(site_edge_port(), Some(9000));
    });
    with_site_edge(Some("http://10.0.0.9"), || {
        assert_eq!(site_edge_address().as_deref(), Some("10.0.0.9"));
        assert!(site_edge_port().is_none());
    });
}

#[test]
fn site_domains_become_tls_routes_to_the_edge() {
    let domain = site_domains::Model {
        id: Uuid::new_v4(),
        site_id: Uuid::new_v4(),
        hostname: "app.example.test".to_string(),
        kind: "custom".to_string(),
        branch: None,
        created_at: chrono::NaiveDateTime::default(),
    };
    let target = domain_target(domain.clone(), "http://10.0.0.9:80");
    assert_eq!(target.id, domain.id);
    assert_eq!(target.hostname, "app.example.test");
    assert!(target.tls);
    assert_eq!(target.backend, "http://10.0.0.9:80");
}

#[test]
fn console_is_served_on_websecure_for_every_platform_host() {
    let hosts = [
        "console.csfx.internal".to_string(),
        "192.168.1.50".to_string(),
    ];
    let entries = platform::console_entries(&hosts, "8000");
    assert_eq!(
        entries["traefik/http/routers/csfx-console/rule"],
        "Host(`console.csfx.internal`) || Host(`192.168.1.50`)"
    );
    assert_eq!(
        entries["traefik/http/routers/csfx-console/entryPoints/0"],
        "websecure"
    );
    assert_eq!(
        entries["traefik/http/services/csfx-console/loadBalancer/servers/0/url"],
        "https://127.0.0.1:8000"
    );
    assert!(entries.keys().all(|key| is_owned_key(key)));
}
