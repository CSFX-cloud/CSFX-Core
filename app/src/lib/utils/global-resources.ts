import { listFunctions } from "$lib/api/functions";
import { listDnsRecords, listGateways, type Gateway } from "$lib/api/ingress";
import { listBuckets, listVolumes, listWorkloads, userOwned, type ResourceGroup, type Workload } from "$lib/api/resource-groups";
import { listSites } from "$lib/api/sites";
import { runtimeLabel } from "$lib/utils/functions";
import { workloadDetails, workloadHref } from "$lib/utils/resource-items";
import { formatBytes } from "$lib/utils/format";
import { knownWorkloadIcon } from "$lib/utils/image-icon";

export interface OverviewRow {
    id: string;
    name: string;
    kind: string;
    service: string;
    brand?: string | null;
    status: string | null;
    detail: string;
    groupId: string | null;
    href: string | null;
    createdAt: string;
}

export type OverviewLoader = (groups: ResourceGroup[]) => Promise<OverviewRow[]>;

const groupHref = (groupId: string | null, path: string) => (groupId ? `/resource-groups/${groupId}${path && `/${path}`}` : null);

async function perGroup<T>(groups: ResourceGroup[], load: (groupId: string) => Promise<T[]>): Promise<T[]> {
    const lists = await Promise.all(groups.map((group) => load(group.id).catch(() => [])));
    return lists.flat();
}

const gatewayRow = (gateway: Gateway): OverviewRow => ({
    id: gateway.id,
    name: gateway.name,
    kind: "API gateway",
    service: "api-gateway",
    status: gateway.status,
    detail: gateway.endpoint,
    groupId: gateway.resource_group_id,
    href: groupHref(gateway.resource_group_id, `gateway/${gateway.id}`),
    createdAt: gateway.created_at,
});

const workloadRow = (workload: Workload): OverviewRow => ({
    id: workload.id,
    name: workload.service_name ?? workload.name,
    kind: workload.runtime_class === "vm" ? "Virtual machine" : "Container",
    service: workload.runtime_class === "vm" ? "virtual-machines" : "docker-containers",
    brand: knownWorkloadIcon(workload.image, workload.runtime_class),
    status: workload.status,
    detail: workloadDetails(workload),
    groupId: workload.resource_group_id,
    href: workload.resource_group_id ? workloadHref(`/resource-groups/${workload.resource_group_id}`, workload, []) : null,
    createdAt: workload.created_at,
});

export const loadSites: OverviewLoader = async (groups) =>
    (await perGroup(groups, listSites)).map((site) => ({
        id: site.id,
        name: site.name,
        kind: "Web app",
        service: "web-apps",
        status: site.latest?.status ?? null,
        detail: site.domains[0] ?? site.repo_url,
        groupId: site.resource_group_id,
        href: groupHref(site.resource_group_id, `site/${site.id}`),
        createdAt: site.created_at,
    }));

export const loadFunctions: OverviewLoader = async (groups) =>
    (await perGroup(groups, listFunctions)).map((fn) => ({
        id: fn.id,
        name: fn.name,
        kind: "Function",
        service: "functions",
        status: fn.current_version_id ? "active" : null,
        detail: `${runtimeLabel(fn.runtime)}, ${fn.memory_mib} MiB`,
        groupId: fn.resource_group_id,
        href: groupHref(fn.resource_group_id, `function/${fn.id}`),
        createdAt: fn.created_at,
    }));

export const loadGateways: OverviewLoader = async (groups) => (await perGroup(groups, listGateways)).map(gatewayRow);

export const loadDnsRecords: OverviewLoader = async (groups) =>
    (await perGroup(groups, listDnsRecords)).map((record) => ({
        id: record.id,
        name: record.name,
        kind: `${record.record_type} record`,
        service: "dns",
        status: null,
        detail: record.value,
        groupId: record.resource_group_id,
        href: groupHref(record.resource_group_id, "settings/general"),
        createdAt: record.created_at,
    }));

export const loadAllResources: OverviewLoader = async (groups) => {
    const [workloads, volumes, buckets, sites, functions, gateways, dnsRecords] = await Promise.all([
        listWorkloads().then(userOwned),
        listVolumes().then(userOwned),
        listBuckets(),
        loadSites(groups),
        loadFunctions(groups),
        perGroup(groups, listGateways),
        loadDnsRecords(groups),
    ]);
    const gatewayWorkloads = new Set(gateways.map((gateway) => gateway.workload_id));
    const volumeRows = volumes.map((volume) => ({
        id: volume.id,
        name: volume.name,
        kind: "Volume",
        service: "block-storage",
        status: volume.status,
        detail: `${volume.size_gb} GB · ${volume.pool}`,
        groupId: volume.resource_group_id,
        href: groupHref(volume.resource_group_id, ""),
        createdAt: volume.created_at,
    }));
    const bucketRows = buckets.map((bucket) => ({
        id: bucket.id,
        name: bucket.name,
        kind: "Bucket",
        service: "object-storage",
        status: bucket.status,
        detail: bucket.quota_max_size ? formatBytes(bucket.quota_max_size) : bucket.global_alias,
        groupId: bucket.resource_group_id,
        href: `/buckets/${bucket.id}`,
        createdAt: bucket.created_at,
    }));
    return [
        ...workloads.filter((workload) => !gatewayWorkloads.has(workload.id)).map(workloadRow),
        ...volumeRows,
        ...bucketRows,
        ...sites,
        ...functions,
        ...gateways.map(gatewayRow),
        ...dnsRecords.map((row) => ({ ...row, href: "/dns" })),
    ];
};
