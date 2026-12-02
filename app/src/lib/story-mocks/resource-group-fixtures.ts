import type { Bucket, ResourceGroup, Volume, Workload } from "$lib/api/resource-groups";
import type { OrganizationUser } from "$lib/api/users";
import type { UserProfile } from "$lib/auth/api";
import { ResourceGroupState } from "$lib/components/resource-group/rg-state.svelte";

const NOW = Date.now();
const SECONDS_AGO = (seconds: number) => new Date(NOW - seconds * 1000).toISOString().slice(0, 19);

export const GROUP_ID = "81760aad-de26-43e7-bb86-83a7e8f7bdbd";
export const NODE_ID = "5f0c2a9e-3b41-4c8e-9d7a-1e2f3a4b5c6d";

export function workload(overrides: Partial<Workload>): Workload {
    return {
        id: crypto.randomUUID(),
        name: "api-backend",
        image: "traefik/whoami",
        cpu_millicores: 250,
        memory_bytes: 268_435_456,
        disk_bytes: 1_073_741_824,
        cpu_limit_millicores: null,
        memory_limit_bytes: null,
        qos_class: "burstable",
        auto_resources: false,
        guest_ip: null,
        recommended_cpu_millicores: null,
        recommended_memory_bytes: null,
        status: "running",
        assigned_agent_id: NODE_ID,
        container_id: null,
        env_vars: null,
        ports: null,
        volume_mounts: null,
        volume_usage: [{ mount_path: "/data", used_bytes: 2_147_483_648, total_bytes: 5_368_709_120, entries: [] }],
        resource_group_id: GROUP_ID,
        stack_id: null,
        service_name: null,
        restart_policy: "always",
        max_restarts: null,
        restart_count: 0,
        runtime_class: "firecracker",
        desired_state: "running",
        cpu_usage_percent: 35,
        memory_usage_bytes: 120_000_000,
        network_rx_bytes: null,
        network_tx_bytes: null,
        stats_updated_at: null,
        created_at: SECONDS_AGO(86_400),
        updated_at: null,
        ...overrides,
    } as Workload;
}

export const volume = (overrides: Partial<Volume>): Volume => ({
    id: crypto.randomUUID(),
    name: "db-data",
    size_gb: 5,
    pool: "csfx-volumes",
    status: "available",
    attached_to_workload: null,
    resource_group_id: GROUP_ID,
    created_at: SECONDS_AGO(86_400),
    ...overrides,
});

export const bucket = (overrides: Partial<Bucket>): Bucket => ({
    id: crypto.randomUUID(),
    name: "backups",
    global_alias: "backups-a1b2",
    exposure: "internal",
    quota_max_size: null,
    quota_max_objects: null,
    status: "active",
    resource_group_id: GROUP_ID,
    created_at: SECONDS_AGO(86_400),
    updated_at: null,
    ...overrides,
});

const previous = workload({ name: "api-backend", status: "running", image: "traefik/whoami:v1.10" });
const rollingNext = workload({ name: "api-backend", status: "running", image: "traefik/whoami:v1.11", replaces_workload_id: previous.id, created_at: SECONDS_AGO(40) });

export const rollout = { previous, next: rollingNext };

export const sampleWorkloads: Workload[] = [
    workload({ name: "nginx-frontend", image: "nginx:alpine" }),
    workload({ name: "redis-cache", image: "redis:7-alpine" }),
    workload({ name: "worker-queue", status: "stopped", desired_state: "stopped" }),
    workload({ name: "batch-import", status: "failed" }),
    workload({ name: "cache-warmer", status: "restarting", restart_count: 3, max_restarts: 5 }),
    previous,
    rollingNext,
];
export const sampleVolumes: Volume[] = [volume({ name: "web-assets" }), volume({ name: "db-data", status: "attached", size_gb: 20 })];
export const sampleBuckets: Bucket[] = [bucket({})];
export const sampleOwners = new Map<string, string>([
    [GROUP_ID, "admin"],
    [sampleWorkloads[0].id, "admin"],
    [sampleWorkloads[1].id, "ben"],
    [rollingNext.id, "ben"],
]);

export const resourceGroup = (overrides: Partial<ResourceGroup>): ResourceGroup => ({
    id: crypto.randomUUID(),
    organization_id: "org-1",
    name: "web-prod",
    description: null,
    internal_cidr: "10.42.0.0/24",
    status: "active",
    icon: "mdi:web",
    color: "#14b8a6",
    pinned: false,
    has_icon_image: false,
    preview_url: null,
    created_at: SECONDS_AGO(2_592_000),
    updated_at: null,
    ...overrides,
});

export const sampleGroup = resourceGroup({ id: GROUP_ID, description: "Public web tier and its data services", pinned: true });
export const sampleGroups: ResourceGroup[] = [
    sampleGroup,
    resourceGroup({ name: "analytics", icon: "mdi:chart-line", color: "#8b5cf6" }),
    resourceGroup({ name: "staging", icon: "mdi:flask-outline", color: "#f59e0b", pinned: true }),
];

const user = (username: string): OrganizationUser => ({
    id: crypto.randomUUID(),
    username,
    email: `${username}@example.com`,
    role_id: "role-admin",
    role_name: "Admin",
    force_password_change: false,
    two_factor_enabled: true,
    gravatar_email: null,
    auth_source: "local",
    joined_at: SECONDS_AGO(5_184_000),
});

export const sampleUsers: OrganizationUser[] = [user("admin"), user("ben"), user("clara")];
export const storyUser: UserProfile = { id: sampleUsers[0].id, username: "admin", email: "admin@example.com", gravatar_email: null, two_factor_enabled: true, force_password_change: false };

export function sampleGroupState(): ResourceGroupState {
    const state = new ResourceGroupState(GROUP_ID);
    state.group = sampleGroup;
    state.workloads = sampleWorkloads;
    state.volumes = sampleVolumes;
    state.buckets = sampleBuckets;
    state.creators = sampleOwners;
    state.users = sampleUsers;
    state.loading = false;
    return state;
}
