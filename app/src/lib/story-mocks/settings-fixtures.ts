import type { ExportRecord, ExportTarget } from "$lib/api/exports";
import type { IdentityProvider } from "$lib/api/identity-providers";
import type { Permission, Role } from "$lib/api/roles";
import type { Node } from "$lib/api/nodes";
import type { CephNode, CephStatus } from "$lib/api/storage";
import type { ReleaseEntry, ReleaseNotes, RolloutStatus, RolloutView } from "$lib/api/system";
import type { OrganizationUser } from "$lib/api/users";
import { sampleNodes } from "./cluster-fixtures";
import { GROUP_ID, sampleUsers } from "./resource-group-fixtures";

const DAY_MS = 86_400_000;
const MIB = 1_048_576;
const NOW = Date.now();
const isoAgo = (ms: number) => new Date(NOW - ms).toISOString();

const release = (version: string, overrides: Partial<ReleaseEntry> = {}): ReleaseEntry => ({
    version,
    tag: `v${version}`,
    prerelease: false,
    html_url: "",
    name: null,
    is_current: false,
    is_newer: false,
    ...overrides,
});

export const sampleReleases: ReleaseEntry[] = [
    release("0.44.0-rc.2", { prerelease: true, is_newer: true, name: "Live migration preview" }),
    release("0.43.0", { is_newer: true, name: "Node detail redesign and SMART health" }),
    release("0.42.0", { is_current: true, name: "Backups and restore" }),
    release("0.41.2", { name: "Gateway hotfix" }),
    release("0.41.0", { name: "Site-to-site VPN" }),
];

const notes = (version: string): ReleaseNotes => ({
    version,
    channel: version.includes("rc") ? "pre" : "stable",
    date: isoAgo(3 * DAY_MS).slice(0, 10),
    breaking: [],
    sections: {
        new: [{ type: "list", items: ["Node detail page with live metrics, disks and alerts", "Export targets with client side encryption"] }],
        improved: [{ type: "list", items: ["Faster scheduling on clusters with many nodes"] }],
        fixed: [{ type: "list", items: ["Traffic chart no longer resets when switching tabs"] }],
    },
});

const permission = (resource: string, action: string): Permission => ({ id: `${resource}.${action}`, name: `${resource}.${action}`, resource, action, description: null });

export const samplePermissions: Permission[] = ["workloads", "volumes", "buckets", "nodes"].flatMap((resource) => ["read", "write", "delete"].map((action) => permission(resource, action)));

const role = (id: string, name: string, description: string, permissions: Permission[], overrides: Partial<Role> = {}): Role => ({
    id,
    name,
    description,
    is_system_role: false,
    permission_ids: permissions.map((entry) => entry.id),
    restrict_resource_groups: false,
    resource_group_ids: [],
    ...overrides,
});

export const sampleRoles: Role[] = [
    role("role-admin", "Administrator", "Full access to the cluster", samplePermissions, { is_system_role: true }),
    role("role-viewer", "Viewer", "Read-only access", samplePermissions.filter((entry) => entry.action === "read"), { is_system_role: true }),
    role("role-dev", "Developer", "Deploys workloads in the staging group", samplePermissions.filter((entry) => entry.resource !== "nodes"), { restrict_resource_groups: true, resource_group_ids: [GROUP_ID] }),
];

export const settingsUsers: OrganizationUser[] = sampleUsers.map((entry, index) => ({
    ...entry,
    email: `${entry.username}@example.com`,
    role_id: sampleRoles[index % sampleRoles.length].id,
    role_name: sampleRoles[index % sampleRoles.length].name,
    two_factor_enabled: index !== 2,
    auth_source: index === 1 ? "oidc" : "local",
}));

const provider = (slug: string, displayName: string, issuer: string, overrides: Partial<IdentityProvider> = {}): IdentityProvider => ({
    id: `idp-${slug}`,
    slug,
    display_name: displayName,
    issuer_url: issuer,
    client_id: "csfx",
    scopes: "openid profile email groups",
    username_claim: "preferred_username",
    email_claim: "email",
    groups_claim: "groups",
    default_role_id: "role-viewer",
    auto_provision: true,
    enabled: true,
    redirect_uri: `https://csfx.example.com/api/auth/oidc/${slug}/callback`,
    user_count: 12,
    ...overrides,
});

export const sampleProviders: IdentityProvider[] = [
    provider("authentik", "Authentik", "https://auth.example.com/application/o/csfx/"),
    provider("entra", "Entra ID", "https://login.microsoftonline.com/7f3c/v2.0", { auto_provision: false, user_count: 3 }),
    provider("keycloak", "Keycloak", "https://sso.example.com/realms/ops", { enabled: false, default_role_id: null, user_count: 0 }),
];

export const sampleTargets: ExportTarget[] = [
    { name: "offsite-s3", kind: "s3", location: "s3://backups-csfx/cluster-a", encrypted: true, default: true },
    { name: "local-disk", kind: "local", location: "/srv/backup/csfx", encrypted: false, default: false },
];

const exportRecord = (id: string, overrides: Partial<ExportRecord>): ExportRecord => ({
    id,
    scope_kind: "config",
    scope_id: null,
    kind: "full",
    target: "offsite-s3",
    status: "completed",
    manifest: {
        format: 2,
        csfx_version: "0.42.0",
        kind: "full",
        parent_export_id: null,
        created_at: isoAgo(DAY_MS),
        consistency: "crash",
        encryption: {},
        artifacts: [
            { name: "postgres.dump", kind: "database", source_id: null, bytes: 182 * MIB, sha256: "", base_export: null },
            { name: "etcd.snapshot", kind: "etcd", source_id: null, bytes: 24 * MIB, sha256: "", base_export: null },
        ],
    },
    error: null,
    created_by: sampleUsers[0].id,
    created_at: isoAgo(DAY_MS),
    finished_at: isoAgo(DAY_MS - 60_000),
    ...overrides,
});

export const sampleExports: ExportRecord[] = [
    exportRecord("7d1c2b3a-0001-4000-8000-000000000001", { scope_kind: "full", kind: "incremental", status: "running", manifest: null, created_at: isoAgo(120_000), finished_at: null }),
    exportRecord("7d1c2b3a-0002-4000-8000-000000000002", {}),
    exportRecord("7d1c2b3a-0003-4000-8000-000000000003", { scope_kind: "bucket", status: "failed", manifest: null, error: "Target offsite-s3 rejected the upload: access denied", created_at: isoAgo(3 * DAY_MS) }),
];

const FLEET_SIZE = 12;
const WAVE_SIZES = [1, 3];
const TARGET_VERSION = "0.43.0";
const WAVE_AGE_SECONDS = 420;

export const fleetNodes: Node[] = Array.from({ length: FLEET_SIZE }, (_, index) => ({
    ...sampleNodes[1],
    id: `9b1e7c4d-0000-4000-8000-${String(index).padStart(12, "0")}`,
    name: `worker-${String(index + 1).padStart(2, "0")}`,
    hostname: `worker-${String(index + 1).padStart(2, "0")}`,
}));

export function sampleRollout(status: RolloutStatus, wave: number, updatedCount: number): RolloutView {
    const nowSeconds = Math.floor(NOW / 1000);
    return {
        version: TARGET_VERSION,
        status,
        wave,
        wave_sizes: WAVE_SIZES,
        wave_started: nowSeconds - WAVE_AGE_SECONDS,
        hosts: fleetNodes.map((node, index) => {
            const wave = WAVE_SIZES.findIndex((size) => index < size);
            return { id: node.id, wave: wave === -1 ? WAVE_SIZES.length : wave, reported_version: index < updatedCount ? TARGET_VERSION : "0.42.0", last_seen: nowSeconds - 20 };
        }),
    };
}

const GIB = 1_073_741_824;

const cephNode = (agentId: string, overrides: Partial<CephNode>): CephNode => ({
    agent_id: agentId,
    data_free_bytes: 96 * GIB,
    free_disks: [],
    has_cluster_secrets: false,
    mon: false,
    osd_id: null,
    osd_device: null,
    osd_file_bytes: null,
    osd_out: false,
    ...overrides,
});

export const cephActive: CephStatus = {
    phase: "active",
    fsid: "4c6b1f0e-2d0a-4f3e-9c1b-7f1d2e3a4b5c",
    osd_file_max_bytes: null,
    status: {
        quorum_names: ["m7a1c2e90", "m9b3d4f01", "mc5e6a7b2"],
        health: { status: "HEALTH_OK" },
        osdmap: { num_osds: 3, num_up_osds: 3, num_in_osds: 3 },
        pgmap: { bytes_used: 42 * GIB, bytes_total: 240 * GIB },
    },
    nodes: [
        cephNode("7a1c2e90-1111-4a7e-8c2d-000000000001", { has_cluster_secrets: true, mon: true, osd_id: 0, osd_file_bytes: 48 * GIB }),
        cephNode("9b3d4f01-2222-4a7e-8c2d-000000000002", { has_cluster_secrets: true, mon: true, osd_id: 1, osd_device: "/dev/nvme1n1" }),
        cephNode("c5e6a7b2-3333-4a7e-8c2d-000000000003", { has_cluster_secrets: true, mon: true, osd_id: 2, osd_file_bytes: 48 * GIB, osd_out: true, data_free_bytes: 6 * GIB }),
    ],
};

export const cephInactive: CephStatus = { phase: "inactive", fsid: null, status: null, osd_file_max_bytes: null, nodes: [cephNode("7a1c2e90-1111-4a7e-8c2d-000000000001", { has_cluster_secrets: true })] };

export const settingsRoutes: Record<string, unknown> = {
    "/system/releases": { current_version: "0.42.0", update_available: true, latest_update: "0.43.0", releases: sampleReleases },
    "/system/update/status": { current_version: "0.42.0", desired_version: null, build_status: null, last_result: "success", paused: false, rollout: null },
    ...Object.fromEntries(sampleReleases.map((entry) => [`/system/releases/${entry.version}/notes`, notes(entry.version)])),
    "/system/releases/0.43.0/sbom": {
        packages: [
            { SPDXID: "SPDXRef-Package-tokio", name: "tokio", versionInfo: "1.48.0", licenseConcluded: "NOASSERTION", licenseDeclared: "MIT" },
            { SPDXID: "SPDXRef-Package-axum", name: "axum", versionInfo: "0.8.6", licenseConcluded: "MIT" },
            { SPDXID: "SPDXRef-Package-svelte", name: "svelte", versionInfo: "5.43.0" },
        ],
    },
    "/roles": sampleRoles,
    "/permissions": samplePermissions,
    "/organization/users": settingsUsers,
    "/organization/roles": sampleRoles,
    "/identity-providers": sampleProviders,
    "/admin/export-targets": sampleTargets,
    "/exports": sampleExports,
    "/admin/settings/notifications": { enabled: true, server_url: "https://ntfy.sh", topic: "csfx-alerts", token_set: true, min_severity: "warning" },
    "/admin/settings/logs-retention": { retention_days: 30 },
    "/admin/settings/vault": { secret_name_pattern: "[A-Z][A-Z0-9_]*" },
    "/admin/settings/ceph": { osd_file_max_gb: null },
    "/storage/ceph": cephActive,
    "/admin/settings/master-scheduling": { enabled: false },
    "/cluster/vip": { vip: { address: "192.168.10.50", prefix_length: 24, router_id: 51 } },
    "/admin/settings/ssh": { enabled: false, effective: false, expires_at: null },
    "/ssh/certificates": [],
};
