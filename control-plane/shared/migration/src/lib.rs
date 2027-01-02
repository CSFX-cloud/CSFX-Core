pub use sea_orm_migration::prelude::*;

mod concurrent_indexes;
mod runner;
pub use concurrent_indexes::{build_concurrent_indexes, ConcurrentIndex, CONCURRENT_INDEXES};
pub use runner::run_pending_migrations;
mod service_grants;
pub use service_grants::{apply_service_grants, ServiceRole, SERVICE_ROLES};

mod m20251026_150747_key;
mod m20251026_150819_invalid_jwt;
mod m20251026_150828_user;
mod m20251026_151103_config;
mod m20251215_175420_add_user_2fa_fields;
mod m20251215_180000_add_rbac_tables;
mod m20251216_190000_add_agents_and_metrics;
mod m20260214_100000_add_registry_tables;
mod m20260303_000000_registry_security;
mod m20260304_000000_pki_certificates;
mod m20260304_120000_drop_api_key_column;
mod m20260305_000000_add_workloads;
mod m20260306_000000_add_volumes;
mod m20260306_120000_add_failover_events;
mod m20260307_000000_add_networks;
mod m20260308_000000_add_org_scoping;
mod m20260309_000000_add_bootstrap_tokens;
mod m20260523_000000_add_ssh_keys;
mod m20260625_000000_add_resource_groups;
mod m20260628_000000_add_volume_mounts;
mod m20260628_100000_rg_cidr_unique_agent_wg;
mod m20260701_000000_add_logs_and_settings;
mod m20260702_000000_add_agent_wg_tunnel_ip;
mod m20260704_000000_add_workload_stacks;
mod m20260710_000000_add_workload_restart_policy;
mod m20260711_000000_add_runtime_class;
mod m20260711_010000_add_agent_cordoned;
mod m20260712_000000_add_workload_lifecycle;
mod m20260712_010000_add_resource_group_vpn_peers;
mod m20260723_000000_add_resource_group_appearance;
mod m20260723_010000_runtime_class_default_firecracker;
mod m20260809_000000_add_user_gravatar_email;
mod m20260816_000000_add_object_storage;
mod m20260816_010000_add_bucket_master_key;
mod m20260816_020000_garage_nodes_agent_id_nullable;
mod m20260918_000000_add_alerts_and_maintenance;
mod m20260919_000000_add_resource_group_icon_image;
mod m20260920_000000_add_resource_group_preview_url;
mod m20261010_000000_add_identity_providers;
mod m20261020_000000_add_node_roles;
mod m20261021_000000_add_ingress_routes;
mod m20261022_000000_remove_self_monitor_agents;
mod m20261023_000000_add_agent_machine_id;
mod m20261024_000000_extend_logs;
mod m20261025_000000_add_ingress_gateways;
mod m20261025_010000_add_dns_records;
mod m20261026_000000_add_resource_scheduling;
mod m20261027_000000_add_workload_guest_ip;
mod m20261028_000000_add_vaults;
mod m20261101_000000_add_sites;
mod m20261101_010000_add_site_artifacts;
mod m20261102_000000_add_site_registry_keys;
mod m20261102_010000_add_site_usage;
mod m20261102_020000_add_image_registries;
mod m20261104_000000_allow_internal_site_domains;
mod m20261107_000000_add_workload_volume_usage;
mod m20261112_000000_add_vpn_peer_owner;
mod m20261113_000000_hash_bootstrap_tokens;
mod m20261113_010000_add_agent_ssh_host_key;
mod m20261114_000000_add_retention_indexes;
mod m20261114_010000_partition_vault_audit;
mod m20261115_010000_add_pending_state_and_idempotency;
mod m20261115_020000_add_site_zone_generation;
mod m20261116_010000_add_audit_log;
mod m20261116_020000_unique_key_name;
mod m20261116_030000_add_pagination_indexes;
mod m20261116_060000_add_agent_rg_wg_ports;
mod m20261117_000000_add_hotpath_indexes;
mod m20261117_010000_add_site_build_env;
mod m20261117_020000_add_site_build_size_and_phases;
mod m20261117_030000_add_workload_secret_versions;
mod m20261117_040000_add_workload_replaces;
mod m20261118_000000_add_exports;
mod m20261120_000000_add_workload_vm_config;
mod m20261128_000000_add_resource_group_access;
mod m20261129_000000_add_workload_status_reason;
mod m20261210_000000_replace_ssh_keys_with_certificates;
mod m20261211_000000_add_workload_master_exclusion;
mod m20261212_000000_add_privileged_maintenance_functions;
mod m20261212_010000_add_audit_forward_sequence;
mod m20261212_020000_add_audit_forward_lock;
mod m20261213_000000_add_workload_events;
mod m20261215_000000_add_agent_attestation_keys;
mod m20261219_000000_add_trace_spans;
mod m20261220_000000_add_export_kind;
mod m20261221_000000_add_ingress_auth_required;
mod m20261222_000000_add_volume_home_agent;
mod m20261222_010000_add_ceph_cluster;
mod m20261223_000000_add_workload_placement_backoff;
mod m20261224_000000_add_functions;
mod m20261224_000000_add_managed_services;
mod m20261224_010000_add_function_operations;
mod m20261224_010000_add_services;
mod m20261224_020000_add_managed_service_alerts;
mod m20270101_000000_add_revocation_pruning;
mod m20270101_010000_add_login_hardening;
mod m20270102_000000_add_bootstrap_token_zone;
pub struct Migrator;

#[async_trait::async_trait]
impl MigratorTrait for Migrator {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        vec![
            Box::new(m20251026_150747_key::Migration),
            Box::new(m20251026_150819_invalid_jwt::Migration),
            Box::new(m20251026_150828_user::Migration),
            Box::new(m20251026_151103_config::Migration),
            Box::new(m20251215_175420_add_user_2fa_fields::Migration),
            Box::new(m20251215_180000_add_rbac_tables::Migration),
            Box::new(m20251216_190000_add_agents_and_metrics::Migration),
            Box::new(m20260214_100000_add_registry_tables::Migration),
            Box::new(m20260303_000000_registry_security::Migration),
            Box::new(m20260304_000000_pki_certificates::Migration),
            Box::new(m20260304_120000_drop_api_key_column::Migration),
            Box::new(m20260305_000000_add_workloads::Migration),
            Box::new(m20260306_000000_add_volumes::Migration),
            Box::new(m20260306_120000_add_failover_events::Migration),
            Box::new(m20260307_000000_add_networks::Migration),
            Box::new(m20260308_000000_add_org_scoping::Migration),
            Box::new(m20260309_000000_add_bootstrap_tokens::Migration),
            Box::new(m20260523_000000_add_ssh_keys::Migration),
            Box::new(m20260625_000000_add_resource_groups::Migration),
            Box::new(m20260628_000000_add_volume_mounts::Migration),
            Box::new(m20260628_100000_rg_cidr_unique_agent_wg::Migration),
            Box::new(m20260701_000000_add_logs_and_settings::Migration),
            Box::new(m20260702_000000_add_agent_wg_tunnel_ip::Migration),
            Box::new(m20260704_000000_add_workload_stacks::Migration),
            Box::new(m20260710_000000_add_workload_restart_policy::Migration),
            Box::new(m20260711_000000_add_runtime_class::Migration),
            Box::new(m20260711_010000_add_agent_cordoned::Migration),
            Box::new(m20260712_000000_add_workload_lifecycle::Migration),
            Box::new(m20260712_010000_add_resource_group_vpn_peers::Migration),
            Box::new(m20260723_000000_add_resource_group_appearance::Migration),
            Box::new(m20260723_010000_runtime_class_default_firecracker::Migration),
            Box::new(m20260809_000000_add_user_gravatar_email::Migration),
            Box::new(m20260816_000000_add_object_storage::Migration),
            Box::new(m20260816_010000_add_bucket_master_key::Migration),
            Box::new(m20260816_020000_garage_nodes_agent_id_nullable::Migration),
            Box::new(m20260918_000000_add_alerts_and_maintenance::Migration),
            Box::new(m20260919_000000_add_resource_group_icon_image::Migration),
            Box::new(m20260920_000000_add_resource_group_preview_url::Migration),
            Box::new(m20261010_000000_add_identity_providers::Migration),
            Box::new(m20261020_000000_add_node_roles::Migration),
            Box::new(m20261021_000000_add_ingress_routes::Migration),
            Box::new(m20261022_000000_remove_self_monitor_agents::Migration),
            Box::new(m20261023_000000_add_agent_machine_id::Migration),
            Box::new(m20261024_000000_extend_logs::Migration),
            Box::new(m20261025_000000_add_ingress_gateways::Migration),
            Box::new(m20261025_010000_add_dns_records::Migration),
            Box::new(m20261026_000000_add_resource_scheduling::Migration),
            Box::new(m20261027_000000_add_workload_guest_ip::Migration),
            Box::new(m20261028_000000_add_vaults::Migration),
            Box::new(m20261101_000000_add_sites::Migration),
            Box::new(m20261101_010000_add_site_artifacts::Migration),
            Box::new(m20261102_000000_add_site_registry_keys::Migration),
            Box::new(m20261102_010000_add_site_usage::Migration),
            Box::new(m20261102_020000_add_image_registries::Migration),
            Box::new(m20261104_000000_allow_internal_site_domains::Migration),
            Box::new(m20261107_000000_add_workload_volume_usage::Migration),
            Box::new(m20261113_000000_hash_bootstrap_tokens::Migration),
            Box::new(m20261113_010000_add_agent_ssh_host_key::Migration),
            Box::new(m20261112_000000_add_vpn_peer_owner::Migration),
            Box::new(m20261114_000000_add_retention_indexes::Migration),
            Box::new(m20261114_010000_partition_vault_audit::Migration),
            Box::new(m20261115_010000_add_pending_state_and_idempotency::Migration),
            Box::new(m20261115_020000_add_site_zone_generation::Migration),
            Box::new(m20261116_010000_add_audit_log::Migration),
            Box::new(m20261116_020000_unique_key_name::Migration),
            Box::new(m20261116_030000_add_pagination_indexes::Migration),
            Box::new(m20261116_060000_add_agent_rg_wg_ports::Migration),
            Box::new(m20261117_000000_add_hotpath_indexes::Migration),
            Box::new(m20261117_010000_add_site_build_env::Migration),
            Box::new(m20261117_020000_add_site_build_size_and_phases::Migration),
            Box::new(m20261117_030000_add_workload_secret_versions::Migration),
            Box::new(m20261117_040000_add_workload_replaces::Migration),
            Box::new(m20261118_000000_add_exports::Migration),
            Box::new(m20261120_000000_add_workload_vm_config::Migration),
            Box::new(m20261128_000000_add_resource_group_access::Migration),
            Box::new(m20261129_000000_add_workload_status_reason::Migration),
            Box::new(m20261210_000000_replace_ssh_keys_with_certificates::Migration),
            Box::new(m20261211_000000_add_workload_master_exclusion::Migration),
            Box::new(m20261212_000000_add_privileged_maintenance_functions::Migration),
            Box::new(m20261212_010000_add_audit_forward_sequence::Migration),
            Box::new(m20261212_020000_add_audit_forward_lock::Migration),
            Box::new(m20261213_000000_add_workload_events::Migration),
            Box::new(m20261215_000000_add_agent_attestation_keys::Migration),
            Box::new(m20261219_000000_add_trace_spans::Migration),
            Box::new(m20261220_000000_add_export_kind::Migration),
            Box::new(m20261221_000000_add_ingress_auth_required::Migration),
            Box::new(m20261222_000000_add_volume_home_agent::Migration),
            Box::new(m20261222_010000_add_ceph_cluster::Migration),
            Box::new(m20261223_000000_add_workload_placement_backoff::Migration),
            Box::new(m20261224_000000_add_managed_services::Migration),
            Box::new(m20261224_010000_add_services::Migration),
            Box::new(m20261224_020000_add_managed_service_alerts::Migration),
            Box::new(m20261224_000000_add_functions::Migration),
            Box::new(m20261224_010000_add_function_operations::Migration),
            Box::new(m20270101_000000_add_revocation_pruning::Migration),
            Box::new(m20270101_010000_add_login_hardening::Migration),
            Box::new(m20270102_000000_add_bootstrap_token_zone::Migration),
        ]
    }
}
