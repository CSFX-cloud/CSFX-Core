use super::*;
use chrono::NaiveDateTime;

fn route(hostname: &str, gateway_id: Option<Uuid>) -> ingress_routes::Model {
    ingress_routes::Model {
        id: Uuid::nil(),
        resource_group_id: Uuid::nil(),
        workload_id: Some(Uuid::nil()),
        function_id: None,
        gateway_id,
        hostname: hostname.to_string(),
        container_port: 80,
        tls: true,
        auth_required: false,
        created_at: NaiveDateTime::default(),
    }
}

fn no_platform() -> PlatformRecord {
    PlatformRecord {
        hostname: "console.csfx.internal".to_string(),
        addresses: Vec::new(),
    }
}

fn gateway() -> GatewayAddress {
    GatewayAddress {
        id: Uuid::from_u128(1),
        endpoint: "gw.prod.csfx.internal".to_string(),
        address: "10.0.0.5".to_string(),
    }
}

#[test]
fn names_below_the_platform_hostname_are_never_published() {
    let manual = dns_records::Model {
        id: Uuid::nil(),
        resource_group_id: Uuid::nil(),
        name: "evil.console.csfx.internal".to_string(),
        record_type: "A".to_string(),
        value: "6.6.6.6".to_string(),
        ttl: 30,
        created_at: NaiveDateTime::default(),
    };
    let routes = [route("login.console.csfx.internal", Some(gateway().id))];
    let records = desired_records(
        "csfx.internal",
        &[gateway()],
        &routes,
        &[],
        &[manual],
        &[no_platform()],
    );
    assert!(records.keys().all(|key| !key.contains("/console/")));
}

#[test]
fn static_site_domains_resolve_to_their_gateway() {
    let hosts = [
        SiteHost {
            hostname: "shop.csfx.internal".to_string(),
            gateway_id: Some(Uuid::from_u128(1)),
            edge_address: None,
        },
        SiteHost {
            hostname: "shop.example.com".to_string(),
            gateway_id: Some(Uuid::from_u128(1)),
            edge_address: None,
        },
        SiteHost {
            hostname: "orphan.csfx.internal".to_string(),
            gateway_id: Some(Uuid::from_u128(9)),
            edge_address: None,
        },
        SiteHost {
            hostname: "direct.csfx.internal".to_string(),
            gateway_id: None,
            edge_address: Some("10.0.0.9".to_string()),
        },
    ];
    let records = desired_records(
        "csfx.internal",
        &[gateway()],
        &[],
        &hosts,
        &[],
        &[no_platform()],
    );
    assert_eq!(
        records["/skydns/internal/csfx/shop/x1"],
        r#"{"host":"10.0.0.5","ttl":30}"#
    );
    assert!(!records.contains_key("/skydns/internal/csfx/orphan/x1"));
    assert!(!records.keys().any(|key| key.contains("example")));
    assert_eq!(
        records["/skydns/internal/csfx/direct/x1"],
        r#"{"host":"10.0.0.9","ttl":30}"#
    );
}

#[test]
fn keys_reverse_labels_under_skydns_root() {
    assert_eq!(
        record_key("web.csfx.internal"),
        "/skydns/internal/csfx/web/x1"
    );
    assert_eq!(zone_prefix("csfx.internal"), "/skydns/internal/csfx/");
}

#[test]
fn zone_membership_requires_a_label_boundary() {
    assert!(in_zone("web.csfx.internal", "csfx.internal"));
    assert!(!in_zone("csfx.internal", "csfx.internal"));
    assert!(!in_zone("webcsfx.internal", "csfx.internal"));
    assert!(!in_zone("web.example.com", "csfx.internal"));
}

#[test]
fn records_cover_endpoint_and_in_zone_routes_only() {
    let routes = [
        route("web.csfx.internal", Some(Uuid::from_u128(1))),
        route("public.example.com", Some(Uuid::from_u128(1))),
        route("orphan.csfx.internal", None),
        route("lost.csfx.internal", Some(Uuid::from_u128(9))),
    ];
    let records = desired_records(
        "csfx.internal",
        &[gateway()],
        &routes,
        &[],
        &[],
        &[no_platform()],
    );
    let keys: Vec<&str> = records.keys().map(String::as_str).collect();
    assert_eq!(
        keys,
        vec![
            "/skydns/internal/csfx/prod/gw/x1",
            "/skydns/internal/csfx/web/x1"
        ]
    );
    assert_eq!(
        records["/skydns/internal/csfx/web/x1"],
        r#"{"host":"10.0.0.5","ttl":30}"#
    );
}

#[test]
fn manual_records_are_published_and_never_override_gateway_names() {
    let manual = |name: &str, value: &str| dns_records::Model {
        id: Uuid::nil(),
        resource_group_id: Uuid::nil(),
        name: name.to_string(),
        record_type: "A".to_string(),
        value: value.to_string(),
        ttl: 60,
        created_at: NaiveDateTime::default(),
    };
    let records = desired_records(
        "csfx.internal",
        &[gateway()],
        &[],
        &[],
        &[
            manual("db.csfx.internal", "10.0.0.9"),
            manual("gw.prod.csfx.internal", "10.9.9.9"),
            manual("elsewhere.example.com", "10.0.0.1"),
        ],
        &[no_platform()],
    );
    assert_eq!(
        records["/skydns/internal/csfx/db/x1"],
        r#"{"host":"10.0.0.9","ttl":60}"#
    );
    assert_eq!(
        records["/skydns/internal/csfx/prod/gw/x1"],
        r#"{"host":"10.0.0.5","ttl":30}"#
    );
    assert_eq!(records.len(), 2);
}

#[test]
fn platform_hostname_gets_one_record_per_distinct_address() {
    let platform = PlatformRecord {
        hostname: "console.csfx.internal".to_string(),
        addresses: vec![
            "10.0.0.2".to_string(),
            "10.0.0.1".to_string(),
            "10.0.0.1".to_string(),
        ],
    };
    let records = desired_records("csfx.internal", &[], &[], &[], &[], &[platform]);
    assert_eq!(
        records["/skydns/internal/csfx/console/x1"],
        r#"{"host":"10.0.0.1","ttl":30}"#
    );
    assert_eq!(
        records["/skydns/internal/csfx/console/x2"],
        r#"{"host":"10.0.0.2","ttl":30}"#
    );
    assert_eq!(records.len(), 2);
}

#[test]
fn tenants_cannot_publish_below_the_storage_hostname() {
    let platforms = [PlatformRecord {
        hostname: storage_hostname("csfx.internal"),
        addresses: vec!["10.0.0.1".to_string()],
    }];
    let routes = [route("evil.s3.csfx.internal", Some(gateway().id))];
    let records = desired_records("csfx.internal", &[gateway()], &routes, &[], &[], &platforms);
    assert_eq!(
        records["/skydns/internal/csfx/s3/x1"],
        r#"{"host":"10.0.0.1","ttl":30}"#
    );
    assert!(records.keys().all(|key| !key.contains("/s3/evil")));
}

#[test]
fn platform_outside_the_zone_is_not_published() {
    let platform = PlatformRecord {
        hostname: "console.example.com".to_string(),
        addresses: vec!["10.0.0.1".to_string()],
    };
    assert!(desired_records("csfx.internal", &[], &[], &[], &[], &[platform]).is_empty());
}

#[test]
fn diff_removes_every_stale_key_under_the_zone() {
    let existing = BTreeMap::from([
        ("/skydns/internal/csfx/old/x1".to_string(), "a".to_string()),
        ("/skydns/internal/csfx/same/x1".to_string(), "b".to_string()),
    ]);
    let desired = BTreeMap::from([
        ("/skydns/internal/csfx/same/x1".to_string(), "b".to_string()),
        ("/skydns/internal/csfx/new/x1".to_string(), "c".to_string()),
    ]);
    let diff = diff_records(&existing, &desired);
    assert_eq!(diff.deletes, vec!["/skydns/internal/csfx/old/x1"]);
    assert_eq!(
        diff.puts,
        vec![("/skydns/internal/csfx/new/x1".to_string(), "c".to_string())]
    );
}

fn with_variables<T>(pairs: &[(&str, Option<&str>)], check: impl FnOnce() -> T) -> T {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let saved: Vec<_> = pairs
        .iter()
        .map(|(name, _)| (*name, std::env::var(name).ok()))
        .collect();
    for (name, value) in pairs {
        match value {
            Some(value) => std::env::set_var(name, value),
            None => std::env::remove_var(name),
        }
    }
    let result = check();
    for (name, value) in saved {
        match value {
            Some(value) => std::env::set_var(name, value),
            None => std::env::remove_var(name),
        }
    }
    result
}

#[test]
fn zone_defaults_and_normalizes_environment_values() {
    with_variables(&[("CSFX_LOCAL_ZONE", None)], || {
        assert_eq!(zone_from_env(), "csfx.internal");
    });
    with_variables(&[("CSFX_LOCAL_ZONE", Some("  .Example.Test. "))], || {
        assert_eq!(zone_from_env(), "example.test");
    });
    with_variables(&[("CSFX_LOCAL_ZONE", Some("  "))], || {
        assert_eq!(zone_from_env(), "csfx.internal");
    });
}

#[test]
fn platform_hostname_defaults_to_the_console_of_the_zone() {
    with_variables(&[("CSFX_PLATFORM_HOSTNAME", None)], || {
        assert_eq!(platform_hostname("csfx.internal"), "console.csfx.internal");
    });
    with_variables(
        &[("CSFX_PLATFORM_HOSTNAME", Some(" .Cloud.Example. "))],
        || {
            assert_eq!(platform_hostname("csfx.internal"), "cloud.example");
        },
    );
    with_variables(&[("CSFX_PLATFORM_HOSTNAME", Some(""))], || {
        assert_eq!(platform_hostname("z.test"), "console.z.test");
    });
}

#[test]
fn dns_servers_are_split_trimmed_and_filtered() {
    with_variables(&[("CSFX_LOCAL_DNS_ADDRESSES", None)], || {
        assert!(servers_from_env().is_empty());
    });
    with_variables(
        &[("CSFX_LOCAL_DNS_ADDRESSES", Some(" 10.0.0.1, ,10.0.0.2 ,"))],
        || assert_eq!(servers_from_env(), vec!["10.0.0.1", "10.0.0.2"]),
    );
}

#[test]
fn hostnames_belong_to_a_zone_only_below_a_dot_boundary() {
    assert!(in_zone("a.csfx.internal", "csfx.internal"));
    assert!(!in_zone("csfx.internal", "csfx.internal"));
    assert!(!in_zone("acsfx.internal", "csfx.internal"));
    assert!(!in_zone("a.other.test", "csfx.internal"));
}

#[test]
fn record_keys_reverse_the_label_order() {
    assert_eq!(record_key("a.b.example"), "/skydns/example/b/a/x1");
    assert_eq!(zone_prefix("csfx.internal"), "/skydns/internal/csfx/");
}
