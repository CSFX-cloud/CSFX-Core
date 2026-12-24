import type { ManagedDatabase } from "$lib/api/databases";
import type { ServerlessFunction } from "$lib/api/functions";
import type { Gateway } from "$lib/api/ingress";
import type { Cluster } from "$lib/api/kubernetes";
import type { Bucket, Volume, Workload } from "$lib/api/resource-groups";
import { formatBytes } from "$lib/utils/format";
import type { Registry } from "$lib/api/registries";
import type { SiteSummary } from "$lib/api/sites";
import type { Vault } from "$lib/api/vaults";

export type ResourceTab = "all" | "compute" | "containers" | "databases" | "storage" | "security";

export interface WorkloadStack {
    stack_id: string;
    stack_name: string;
    children: Workload[];
}

export type ResourceItem =
    | { kind: "container"; data: Workload }
    | { kind: "vm"; data: Workload }
    | { kind: "stack"; data: WorkloadStack }
    | { kind: "volume"; data: Volume }
    | { kind: "bucket"; data: Bucket }
    | { kind: "vault"; data: Vault }
    | { kind: "site"; data: SiteSummary }
    | { kind: "registry"; data: Registry }
    | { kind: "function"; data: ServerlessFunction }
    | { kind: "cluster"; data: Cluster }
    | { kind: "database"; data: ManagedDatabase };

export function groupWorkloadsByStack(items: Workload[]): ResourceItem[] {
    const standalone: Workload[] = [];
    const stacks = new Map<string, Workload[]>();

    for (const workload of items) {
        if (!workload.stack_id) {
            standalone.push(workload);
            continue;
        }
        const children = stacks.get(workload.stack_id) ?? [];
        children.push(workload);
        stacks.set(workload.stack_id, children);
    }

    const stackItems = Array.from(stacks.entries()).map(
        ([stackId, children]): ResourceItem => ({
            kind: "stack",
            data: { stack_id: stackId, stack_name: `Stack ${stackId.slice(0, 8)}`, children },
        }),
    );

    return [
        ...standalone.map((w): ResourceItem => ({ kind: w.runtime_class === "vm" ? "vm" : "container", data: w })),
        ...stackItems,
    ];
}

export function buildResourceItems(
    workloads: Workload[],
    volumes: Volume[],
    buckets: Bucket[],
    vaults: Vault[],
    sites: SiteSummary[],
    registries: Registry[],
    functions: ServerlessFunction[],
    clusters: Cluster[] = [],
    databases: ManagedDatabase[] = [],
): ResourceItem[] {
    return [
        ...groupWorkloadsByStack(workloads),
        ...volumes.filter((volume) => !volume.attached_to_workload).map((data): ResourceItem => ({ kind: "volume", data })),
        ...buckets.map((data): ResourceItem => ({ kind: "bucket", data })),
        ...vaults.map((data): ResourceItem => ({ kind: "vault", data })),
        ...sites.map((data): ResourceItem => ({ kind: "site", data })),
        ...registries.map((data): ResourceItem => ({ kind: "registry", data })),
        ...functions.map((data): ResourceItem => ({ kind: "function", data })),
        ...clusters.map((data): ResourceItem => ({ kind: "cluster", data })),
        ...databases.map((data): ResourceItem => ({ kind: "database", data })),
    ];
}

function matchesTab(item: ResourceItem, tab: ResourceTab): boolean {
    switch (tab) {
        case "all":
            return true;
        case "compute":
            return item.kind === "vm" || item.kind === "site" || item.kind === "function";
        case "containers":
            return item.kind === "container" || item.kind === "stack" || item.kind === "registry" || item.kind === "cluster";
        case "databases":
            return item.kind === "database";
        case "storage":
            return item.kind === "volume" || item.kind === "bucket";
        case "security":
            return item.kind === "vault";
    }
}

export function filterResources(items: ResourceItem[], tab: ResourceTab): ResourceItem[] {
    return items.filter((item) => matchesTab(item, tab));
}

export function itemStatus(item: ResourceItem): string {
    switch (item.kind) {
        case "stack":
            return stackStatus(item.data.children);
        case "vault":
            return item.data.sealed ? "sealed" : "active";
        case "site":
            return item.data.latest?.status ?? "no deployment";
        case "registry":
            return "active";
        case "function":
            return item.data.current_version_id ? "active" : "no version";
        default:
            return item.data.status;
    }
}

export function resourceName(item: ResourceItem): string {
    if (item.kind === "stack") return item.data.stack_name;
    if (item.kind === "container" || item.kind === "vm") return item.data.service_name ?? item.data.name;
    return item.data.name;
}

export function searchResources(items: ResourceItem[], query: string): ResourceItem[] {
    const needle = query.trim().toLowerCase();
    return needle ? items.filter((item) => resourceName(item).toLowerCase().includes(needle)) : items;
}

export function stackStatus(children: Workload[]): string {
    if (children.every((c) => c.status === "running")) return "running";
    if (children.some((c) => c.status === "failed" || c.status === "error")) return "failed";
    if (children.every((c) => c.status === "stopped")) return "stopped";
    return "pending";
}

export function workloadHref(base: string, workload: Workload, gateways: Gateway[]): string {
    const gateway = gateways.find((candidate) => candidate.workload_id === workload.id);
    if (gateway) return `${base}/gateway/${gateway.id}`;
    return `${base}/${workload.runtime_class === "vm" ? "vm" : "container"}/${workload.id}`;
}

const MILLICORES_PER_CORE = 1000;

export function workloadDetails(workload: Workload): string {
    if (workload.runtime_class === "vm") {
        return `${workload.cpu_millicores / MILLICORES_PER_CORE} vCPU \u00b7 ${formatBytes(workload.memory_bytes)}`;
    }
    const port = workload.ports?.[0]?.container_port;
    return port ? `${workload.image} \u00b7 port ${port}` : workload.image;
}
