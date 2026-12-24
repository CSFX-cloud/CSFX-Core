import type { DnsRecord, Gateway } from "$lib/api/ingress";
import type { Workload } from "$lib/api/resource-groups";
import type { LogEntry } from "$lib/api/logs";
import type { SiteSummary } from "$lib/api/sites";
import type { OverviewRow } from "$lib/utils/global-resources";
import { storyApiRoutes } from "./api-mock";
import { sampleFunction } from "./function-fixtures";
import { GROUP_ID, bucket, sampleBuckets, sampleGroups, sampleUsers, sampleVolumes, sampleWorkloads, volume, workload } from "./resource-group-fixtures";

const ANALYTICS_ID = sampleGroups[1].id;
const CREATED = "2026-11-18T09:30:00";

const analyticsWorkloads = [
    workload({ name: "build-runner", runtime_class: "vm", image: "ubuntu-24.04", cpu_millicores: 2000, memory_bytes: 4_294_967_296, resource_group_id: ANALYTICS_ID }),
    workload({ name: "postgres", image: "postgres:16", resource_group_id: ANALYTICS_ID }),
    workload({ name: "ingest-worker", status: "pending", resource_group_id: ANALYTICS_ID }),
];
const gatewayWorkload = workload({ name: "edge-gateway", image: "traefik:v3" });

const gateway: Gateway = {
    id: crypto.randomUUID(),
    resource_group_id: GROUP_ID,
    workload_id: gatewayWorkload.id,
    name: "edge-gateway",
    http_port: 80,
    https_port: 443,
    endpoint: "10.42.0.12:443",
    status: "running",
    created_at: CREATED,
};

const site: SiteSummary = {
    id: crypto.randomUUID(),
    resource_group_id: GROUP_ID,
    name: "marketing-site",
    mode: "static",
    repo_url: "https://git.example.com/acme/marketing",
    production_branch: "main",
    root_dir: "",
    framework: "sveltekit",
    install_command: null,
    build_command: null,
    output_dir: null,
    start_command: null,
    container_port: null,
    build_size: "small",
    vault_id: null,
    gateway_id: gateway.id,
    git_token_secret: null,
    preview_enabled: false,
    current_deployment_id: null,
    created_at: CREATED,
    domains: ["www.acme.example"],
    current: null,
    latest: null,
};

const dnsRecord = (name: string, groupId: string, value: string): DnsRecord => ({
    id: crypto.randomUUID(),
    resource_group_id: groupId,
    name,
    record_type: "A",
    value,
    ttl: 300,
    created_at: CREATED,
});

export const created = (targetId: string, userIndex: number, action = "workload.create") =>
    ({ action, target_id: targetId, actor_user_id: sampleUsers[userIndex].id }) as LogEntry;

export const groupRoutes = (resource: string, byGroup: Record<string, unknown[]> = {}, groups = sampleGroups) =>
    Object.fromEntries(groups.map((group) => [`/resource-groups/${group.id}/${resource}`, byGroup[group.id] ?? []]));

const emptyGroupRoutes = { ...groupRoutes("sites"), ...groupRoutes("functions"), ...groupRoutes("gateways"), ...groupRoutes("dns-records") };

export const allResourcesApiRoutes: Record<string, unknown> = {
    ...storyApiRoutes,
    "/workloads": [...sampleWorkloads, gatewayWorkload, ...analyticsWorkloads],
    "/volumes": [...sampleVolumes, volume({ name: "warehouse", size_gb: 100, resource_group_id: ANALYTICS_ID })],
    "/buckets": [...sampleBuckets, bucket({ name: "raw-events", global_alias: "raw-events-c3d4", quota_max_size: 53_687_091_200, resource_group_id: ANALYTICS_ID })],
    ...groupRoutes("sites", { [GROUP_ID]: [site] }),
    ...groupRoutes("functions", { [GROUP_ID]: [sampleFunction(GROUP_ID)] }),
    ...groupRoutes("gateways", { [GROUP_ID]: [gateway] }),
    ...groupRoutes("dns-records", { [GROUP_ID]: [dnsRecord("www", GROUP_ID, "10.42.0.12")], [ANALYTICS_ID]: [dnsRecord("metrics", ANALYTICS_ID, "10.43.0.8")] }),
    "/organization/users": sampleUsers,
    "/logs": { entries: [created(sampleWorkloads[0].id, 0), created(analyticsWorkloads[0].id, 1), created(gateway.id, 2)], total: 3, has_more: false },
};

export const allRunning = (workloads: Workload[]) => workloads.map((item) => ({ ...item, status: "running" }));

export const healthyApiRoutes: Record<string, unknown> = { ...allResourcesApiRoutes, "/workloads": allRunning(allResourcesApiRoutes["/workloads"] as Workload[]) };

export const emptyApiRoutes: Record<string, unknown> = { ...storyApiRoutes, ...emptyGroupRoutes, "/workloads": [], "/volumes": [], "/buckets": [] };

export const failingApiRoutes: Record<string, unknown> = Object.fromEntries(Object.entries(emptyApiRoutes).filter(([path]) => path !== "/workloads"));

export const sampleOverviewRows: OverviewRow[] = [
    { id: sampleWorkloads[0].id, name: "nginx-frontend", kind: "Container", service: "docker-containers", brand: "logos:nginx", status: "running", detail: "nginx:alpine", groupId: GROUP_ID, href: `/resource-groups/${GROUP_ID}/container/${sampleWorkloads[0].id}`, createdAt: CREATED },
    { id: analyticsWorkloads[0].id, name: "build-runner", kind: "Virtual machine", service: "virtual-machines", status: "failed", detail: "2 vCPU · 4 GB", groupId: ANALYTICS_ID, href: `/resource-groups/${ANALYTICS_ID}/vm/${analyticsWorkloads[0].id}`, createdAt: CREATED },
    { id: sampleVolumes[0].id, name: "web-assets", kind: "Volume", service: "block-storage", status: "available", detail: "5 GB · csfx-volumes", groupId: GROUP_ID, href: `/resource-groups/${GROUP_ID}`, createdAt: CREATED },
    { id: gateway.id, name: "edge-gateway", kind: "API gateway", service: "api-gateway", status: "running", detail: gateway.endpoint, groupId: GROUP_ID, href: `/resource-groups/${GROUP_ID}/gateway/${gateway.id}`, createdAt: CREATED },
    { id: crypto.randomUUID(), name: "metrics", kind: "A record", service: "dns", status: null, detail: "10.43.0.8", groupId: ANALYTICS_ID, href: "/dns", createdAt: CREATED },
];

export const sampleGroupMap = new Map(sampleGroups.map((group) => [group.id, group]));
export const sampleRowOwners = new Map([[sampleWorkloads[0].id, "admin"], [gateway.id, "clara"]]);
