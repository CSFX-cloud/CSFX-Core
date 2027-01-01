use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::{
    ConnectionTrait, DatabaseConnection, Statement, TransactionTrait,
};

pub struct ServiceRole {
    pub name: &'static str,
    pub write: &'static [&'static str],
    pub read: &'static [&'static str],
    pub append: &'static [&'static str],
    pub execute: &'static [&'static str],
    pub reads_everything: bool,
}

const SHARED_WRITE: &str = "logs";
const SHARED_APPEND: &str = "audit_log";

pub const SERVICE_ROLES: &[ServiceRole] = &[
    ServiceRole {
        name: "csfx_gateway",
        write: &[
            "agent_rg_wg_ports",
            "agents",
            "bootstrap_tokens",
            "dns_records",
            "exports",
            "function_invocations",
            "function_jobs",
            "function_quotas",
            "function_schedules",
            "function_versions",
            "functions",
            "idempotency_keys",
            "identity_providers",
            "idp_group_mappings",
            "image_registries",
            "image_registry_tokens",
            "ingress_gateways",
            "ingress_routes",
            "invalid_jwt",
            "key",
            "managed_services",
            "oidc_exchange_codes",
            "oidc_login_states",
            "organization",
            "permission",
            "resource_group_quotas",
            "resource_group_site_links",
            "resource_group_vpn_peers",
            "resource_groups",
            "role",
            "role_permission",
            "role_resource_groups",
            "services",
            "site_deployments",
            "site_domains",
            "site_env_vars",
            "sites",
            "ssh_certificate_requests",
            "system_settings",
            "trace_spans",
            "user",
            "user_identities",
            "user_organization",
            "user_recovery_codes",
            "vault_grants",
            "vault_reveal_approvals",
            "vaults",
            "workloads",
        ],
        read: &[],
        append: &["vault_audit"],
        execute: &["prune_audit_log(timestamptz)"],
        reads_everything: true,
    },
    ServiceRole {
        name: "csfx_registry",
        write: &[
            "agent_api_keys",
            "agent_attestation_keys",
            "agent_certificates",
            "agent_metrics",
            "agents",
            "bootstrap_tokens",
            "certificate_revocations",
            "registry_tokens",
        ],
        read: &["system_settings"],
        append: &[],
        execute: &[],
        reads_everything: false,
    },
    ServiceRole {
        name: "csfx_scheduler",
        write: &[
            "dns_records",
            "ingress_routes",
            "network_members",
            "volumes",
            "workload_stacks",
            "workloads",
        ],
        read: &[
            "agent_metrics",
            "agents",
            "buckets",
            "ingress_gateways",
            "resource_groups",
            "services",
            "site_deployments",
            "system_settings",
            "workload_events",
        ],
        append: &[],
        execute: &[],
        reads_everything: false,
    },
    ServiceRole {
        name: "csfx_volume_manager",
        write: &["ceph_cluster", "ceph_nodes", "volume_snapshots", "volumes"],
        read: &["agents", "system_settings"],
        append: &[],
        execute: &[],
        reads_everything: false,
    },
    ServiceRole {
        name: "csfx_failover_controller",
        write: &[
            "agent_certificates",
            "agent_metrics",
            "agents",
            "failover_events",
            "invalid_jwt",
            "site_deployments",
            "trace_spans",
        ],
        read: &[
            "managed_services",
            "sites",
            "system_settings",
            "volumes",
            "workloads",
        ],
        append: &[],
        execute: &[
            "ensure_vault_audit_partitions()",
            "prune_certificate_revocations(timestamp)",
        ],
        reads_everything: false,
    },
    ServiceRole {
        name: "csfx_sdn_controller",
        write: &["network_members", "network_policies", "networks"],
        read: &[],
        append: &[],
        execute: &[],
        reads_everything: false,
    },
    ServiceRole {
        name: "csfx_object_storage",
        write: &["bucket_access_keys", "buckets", "garage_nodes"],
        read: &["agents"],
        append: &[],
        execute: &[],
        reads_everything: false,
    },
    ServiceRole {
        name: "csfx_site_builder",
        write: &[
            "image_registry_tokens",
            "ingress_routes",
            "site_artifacts",
            "site_deployments",
            "site_domains",
            "site_registry_keys",
            "site_usage_hourly",
            "sites",
        ],
        read: &["agent_api_keys", "agents", "image_registries", "workloads"],
        append: &[],
        execute: &[],
        reads_everything: false,
    },
];

fn quoted(tables: &[&str]) -> String {
    tables
        .iter()
        .map(|table| format!("public.\"{table}\""))
        .collect::<Vec<_>>()
        .join(", ")
}

fn grant_tables(privileges: &str, tables: &[&str], role: &str) -> Option<String> {
    (!tables.is_empty()).then(|| format!("GRANT {privileges} ON {} TO {role}", quoted(tables)))
}

fn statements(role: &ServiceRole) -> Vec<String> {
    let name = role.name;
    let mut statements = vec![
        format!("REVOKE ALL ON ALL TABLES IN SCHEMA public FROM {name}"),
        format!("REVOKE ALL ON ALL SEQUENCES IN SCHEMA public FROM {name}"),
        format!("GRANT USAGE ON SCHEMA public TO {name}"),
        format!("GRANT USAGE ON ALL SEQUENCES IN SCHEMA public TO {name}"),
    ];
    let write = [role.write, &[SHARED_WRITE]].concat();
    let append = [role.append, &[SHARED_APPEND]].concat();
    statements.extend(grant_tables("SELECT, INSERT, UPDATE, DELETE", &write, name));
    statements.extend(grant_tables("INSERT", &append, name));
    statements.extend(grant_tables("SELECT", role.read, name));
    if role.reads_everything {
        statements.push(format!(
            "GRANT SELECT ON ALL TABLES IN SCHEMA public TO {name}"
        ));
        statements.push(format!(
            "GRANT SELECT ON ALL SEQUENCES IN SCHEMA public TO {name}"
        ));
        statements.push(format!(
            "ALTER DEFAULT PRIVILEGES IN SCHEMA public GRANT SELECT ON TABLES TO {name}"
        ));
    }
    statements.extend(
        role.execute
            .iter()
            .map(|function| format!("GRANT EXECUTE ON FUNCTION public.{function} TO {name}")),
    );
    statements
}

async fn role_exists(db: &impl ConnectionTrait, name: &str) -> Result<bool, DbErr> {
    let statement = Statement::from_sql_and_values(
        db.get_database_backend(),
        "SELECT 1 FROM pg_roles WHERE rolname = $1",
        [name.into()],
    );
    Ok(db.query_one(statement).await?.is_some())
}

pub async fn apply_service_grants(db: &DatabaseConnection) -> Result<(), DbErr> {
    let transaction = db.begin().await?;
    for role in SERVICE_ROLES {
        if !role_exists(&transaction, role.name).await? {
            continue;
        }
        for statement in statements(role) {
            transaction.execute_unprepared(&statement).await?;
        }
    }
    transaction.commit().await
}
