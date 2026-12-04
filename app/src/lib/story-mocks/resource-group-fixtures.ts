import type { UsageHistoryPoint } from "$lib/api/nodes";
import type { Bucket, ResourceGroup, Volume, Workload } from "$lib/api/resource-groups";
import type { OrganizationUser } from "$lib/api/users";
import type { UserProfile } from "$lib/auth/api";
import { ResourceGroupState } from "$lib/components/resource-group/rg-state.svelte";

const NOW = Date.now();
const SECONDS_AGO = (seconds: number) => new Date(NOW - seconds * 1000).toISOString().slice(0, 19);

export const GROUP_ID = "81760aad-de26-43e7-bb86-83a7e8f7bdbd";
export const NODE_ID = "5f0c2a9e-3b41-4c8e-9d7a-1e2f3a4b5c6d";
const WEB_ASSETS_ID = "a1b2c3d4-0001-4000-8000-000000000001";
const DB_DATA_ID = "a1b2c3d4-0002-4000-8000-000000000002";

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

const vm = (overrides: Partial<Workload>): Workload =>
    workload({
        runtime_class: "vm",
        image: "ubuntu-24.04-cloudimg",
        cpu_millicores: 2000,
        memory_bytes: 4_294_967_296,
        disk_bytes: 21_474_836_480,
        memory_usage_bytes: 1_610_612_736,
        volume_usage: null,
        vm_config: { architecture: "x86_64", nic_model: "virtio", extra_nics: [{ ip: "10.42.0.21" }] },
        ...overrides,
    });

export const sampleVms = {
    running: vm({ name: "build-runner", guest_ip: "10.42.0.20", network_rx_bytes: 1_288_490_188, network_tx_bytes: 402_653_184, volume_mounts: [{ volume_id: WEB_ASSETS_ID, mount_path: "/dev/vdb" }] }),
    stopped: vm({ name: "windows-test", image: "windows-server-2025", status: "stopped", desired_state: "stopped", guest_ip: "10.42.0.30", vm_config: { architecture: "x86_64", nic_model: "e1000e" } }),
};

export const sampleWorkloads: Workload[] = [
    workload({
        name: "nginx-frontend",
        image: "nginx:alpine",
        ports: [
            { container_port: 80, protocol: "tcp", rg_port: 8080, node_port: 30080 },
            { container_port: 443, protocol: "tcp", rg_port: null, node_port: null },
        ],
        network_rx_bytes: 734_003_200,
        network_tx_bytes: 215_040_000,
        volume_mounts: [
            { volume_id: WEB_ASSETS_ID, mount_path: "/usr/share/nginx/html" },
            { volume_id: DB_DATA_ID, mount_path: "/var/cache/nginx" },
        ],
        volume_usage: [
            {
                mount_path: "/usr/share/nginx/html",
                used_bytes: 2_147_483_648,
                total_bytes: 5_368_709_120,
                entries: [
                    { name: "assets", bytes: 1_073_741_824 },
                    { name: "uploads", bytes: 536_870_912 },
                ],
            },
            { mount_path: "/var/cache/nginx", used_bytes: 6_442_450_944, total_bytes: 21_474_836_480, entries: [{ name: "proxy", bytes: 4_294_967_296 }] },
        ],
    }),
    workload({ name: "redis-cache", image: "redis:7-alpine" }),
    workload({ name: "worker-queue", status: "stopped", desired_state: "stopped" }),
    workload({ name: "batch-import", status: "failed" }),
    workload({ name: "cache-warmer", status: "restarting", restart_count: 3, max_restarts: 5 }),
    previous,
    rollingNext,
    sampleVms.running,
    sampleVms.stopped,
];
export const sampleVolumes: Volume[] = [volume({ id: WEB_ASSETS_ID, name: "web-assets" }), volume({ id: DB_DATA_ID, name: "db-data", status: "attached", size_gb: 20 })];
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

const HISTORY_POINTS = 40;
const HISTORY_STEP_SECONDS = 30;

export const usageHistory = (): UsageHistoryPoint[] =>
    Array.from({ length: HISTORY_POINTS }, (_, index) => ({
        bucket: new Date(NOW - (HISTORY_POINTS - index) * HISTORY_STEP_SECONDS * 1000).toISOString(),
        cpu: 35 + 22 * Math.sin(index / 4) + (index % 5) * 2,
        memory: 44 + 8 * Math.sin(index / 9) + index * 0.2,
        disk: 37 + index * 0.05,
        rx_bps: 2_400_000 + 1_600_000 * Math.sin(index / 3) + (index % 7) * 180_000,
        tx_bps: 900_000 + 600_000 * Math.cos(index / 5) + (index % 4) * 90_000,
    }));

let pollCount = 0;

export function liveWorkloads(): Workload[] {
    pollCount += 1;
    return sampleWorkloads.map((entry) =>
        entry.status === "running"
            ? { ...entry, cpu_usage_percent: 35 + 20 * Math.sin(pollCount), memory_usage_bytes: 120_000_000 + pollCount * 2_000_000, stats_updated_at: new Date().toISOString() }
            : entry,
    );
}
