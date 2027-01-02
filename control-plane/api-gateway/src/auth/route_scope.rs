#[derive(Debug, PartialEq, Eq)]
pub enum RouteScope<'a> {
    Group,
    Resource(&'a str),
    HandlerScoped,
    Global,
}

const HANDLER_SCOPED_ROUTES: &[&str] = &[
    "/buckets",
    "/events",
    "/exports",
    "/logs",
    "/logs/export",
    "/logs/facets",
    "/logs/trend",
    "/networks",
    "/resource-groups",
    "/roles",
    "/roles/{id}",
    "/system/resource-counts",
    "/telemetry/latency",
    "/telemetry/traces",
    "/telemetry/traces/{trace_id}",
    "/topology",
    "/volumes",
    "/workload-stacks",
    "/workloads",
];

const GLOBAL_ROUTES: &[&str] = &[
    "/2fa/disable",
    "/2fa/enable",
    "/2fa/setup",
    "/admin/export-targets",
    "/admin/export-targets/{name}",
    "/admin/export-targets/{name}/test",
    "/admin/settings/ceph",
    "/admin/settings/logs-retention",
    "/admin/settings/master-scheduling",
    "/admin/settings/notifications",
    "/admin/settings/notifications/test",
    "/admin/settings/ssh",
    "/admin/settings/vault",
    "/agents",
    "/agents/mesh-peers",
    "/agents/self/ceph",
    "/agents/self/ceph-key",
    "/agents/self/logs",
    "/agents/self/registry-token",
    "/agents/self/storage",
    "/agents/self/volumes",
    "/agents/self/workloads",
    "/agents/self/workloads/stats",
    "/agents/self/workloads/{id}/restart-ack",
    "/agents/{agent_id}/maintenance",
    "/agents/{id}",
    "/agents/{id}/cordon",
    "/agents/{id}/disks",
    "/agents/{id}/drain",
    "/agents/{id}/metrics",
    "/agents/{id}/metrics/latest",
    "/agents/{id}/metrics/stream",
    "/agents/{id}/metrics/ticket",
    "/agents/{id}/name",
    "/agents/{id}/overcommit",
    "/agents/{id}/power",
    "/agents/{id}/uncordon",
    "/agents/{id}/zone",
    "/auth/oidc/exchange",
    "/auth/oidc/{slug}/callback",
    "/auth/oidc/{slug}/start",
    "/auth/providers",
    "/callbacks/{id}/artifact",
    "/callbacks/{id}/complete",
    "/callbacks/{id}/log",
    "/change-email",
    "/change-gravatar-email",
    "/change-password",
    "/cluster/join-tokens",
    "/cluster/masters",
    "/cluster/masters/join",
    "/cluster/masters/promote",
    "/cluster/masters/vip",
    "/cluster/nodes/{id}",
    "/cluster/vip",
    "/dns/zone",
    "/events/resolve",
    "/events/{event_id}/resolve",
    "/hooks/sites/{site_id}/{secret}",
    "/identity-providers",
    "/identity-providers/{id}",
    "/identity-providers/{id}/group-mappings",
    "/identity-providers/{id}/test",
    "/ingress-auth/authorize",
    "/ingress-auth/callback",
    "/ingress-auth/verify",
    "/internal/agent-stream",
    "/login",
    "/logout",
    "/object-storage/cluster",
    "/organization",
    "/organization/roles",
    "/organization/users",
    "/organization/users/{user_id}",
    "/organization/users/{user_id}/role",
    "/permissions",
    "/profile",
    "/public-key",
    "/ready",
    "/registry/admin/agents",
    "/registry/admin/agents/pending",
    "/registry/admin/agents/pending/{id}",
    "/registry/admin/agents/pre-register",
    "/registry/admin/agents/{id}",
    "/registry/admin/agents/{id}/endpoint",
    "/registry/admin/agents/{id}/revoke",
    "/registry/admin/bootstrap-tokens",
    "/registry/admin/bootstrap-tokens/{id}/revoke",
    "/registry/admin/statistics",
    "/registry/admin/tokens",
    "/registry/agents/register",
    "/registry/agents/{id}/certificate",
    "/registry/agents/{id}/heartbeat",
    "/registry/agents/{id}/rotate-certificate",
    "/registry/health",
    "/registry/pki/crl",
    "/registry/token",
    "/resource-groups/agent/active-ids",
    "/resource-groups/suggest-cidr",
    "/s3/{bucket}/{*path}",
    "/settings/avatar-fallback",
    "/setup",
    "/setup/ca.crt",
    "/setup/join",
    "/setup/status",
    "/ssh/certificates",
    "/ssh/certificates/{id}",
    "/ssh/certificates/{id}/approve",
    "/storage/ceph",
    "/system/health",
    "/system/info",
    "/system/metrics",
    "/system/releases",
    "/system/releases/{version}/notes",
    "/system/releases/{version}/sbom",
    "/system/stats",
    "/system/stats/history",
    "/system/stats/usage",
    "/system/update",
    "/system/update/pause",
    "/system/update/resume",
    "/system/update/status",
    "/validate-session",
];

pub fn classify(route: &str) -> Option<RouteScope<'_>> {
    let route = route.strip_prefix("/api").unwrap_or(route);
    if HANDLER_SCOPED_ROUTES.contains(&route) {
        return Some(RouteScope::HandlerScoped);
    }
    if GLOBAL_ROUTES.contains(&route) {
        return Some(RouteScope::Global);
    }
    let mut segments = route.trim_start_matches('/').split('/');
    let kind = segments.next()?;
    if !segments.next()?.starts_with('{') {
        return None;
    }
    match kind {
        "resource-groups" => Some(RouteScope::Group),
        "workloads" | "workload-stacks" | "volumes" | "buckets" | "networks" | "exports" => {
            Some(RouteScope::Resource(kind))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{classify, RouteScope, GLOBAL_ROUTES, HANDLER_SCOPED_ROUTES};
    use crate::{
        functions::history::History,
        routes::{agent_stream::AgentStreamRegistry, create_router},
        service_client::ServiceClient,
        AppState,
    };
    use sea_orm::DatabaseConnection;
    use std::collections::BTreeSet;
    use uuid::Uuid;

    fn registered_routes() -> BTreeSet<String> {
        rustls::crypto::ring::default_provider()
            .install_default()
            .ok();
        let db = DatabaseConnection::default();
        let state = AppState {
            function_history: History::start(db.clone()),
            db_conn: db.clone(),
            agent_db: db.clone(),
            agent_log_db: db,
            service_client: ServiceClient::new(),
            default_org_id: Uuid::nil(),
            agent_stream_registry: AgentStreamRegistry::new(),
            openbao: None,
            site_builder: None,
        };
        format!("{:?}", create_router(state))
            .split('"')
            .filter_map(|text| text.strip_prefix("/api/"))
            .map(|route| format!("/{route}"))
            .collect()
    }

    #[tokio::test]
    async fn every_route_belongs_to_a_group_or_an_explicit_list() {
        let routes = registered_routes();
        assert!(routes.contains("/networks/{id}"), "{routes:?}");
        let unassigned: Vec<_> = routes
            .iter()
            .filter(|route| classify(route).is_none())
            .collect();
        assert!(unassigned.is_empty(), "{unassigned:#?}");
        let stale: Vec<_> = HANDLER_SCOPED_ROUTES
            .iter()
            .chain(GLOBAL_ROUTES)
            .filter(|route| !routes.contains(**route))
            .collect();
        assert!(stale.is_empty(), "{stale:#?}");
    }

    #[test]
    fn unknown_routes_have_no_scope() {
        assert_eq!(classify("/api/secret-things"), None);
        assert_eq!(classify("/api/secret-things/{id}"), None);
        assert_eq!(classify("/api/networks/unlisted"), None);
        assert_eq!(
            classify("/api/networks/{id}/policies"),
            Some(RouteScope::Resource("networks"))
        );
        assert_eq!(
            classify("/api/resource-groups/{id}/vaults"),
            Some(RouteScope::Group)
        );
    }
}
