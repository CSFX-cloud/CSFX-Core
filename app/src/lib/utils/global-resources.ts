import { listDnsRecords, listGateways } from "$lib/api/ingress";
import { listBuckets, listVolumes, listWorkloads, type ResourceGroup } from "$lib/api/resource-groups";
import { listSites } from "$lib/api/sites";
import { workloadDetails } from "$lib/utils/resource-items";
import { formatBytes } from "$lib/utils/format";

export interface OverviewRow {
    id: string;
    name: string;
    kind: string;
    status: string | null;
    detail: string;
    groupId: string | null;
    href: string | null;
    createdAt: string;
}

export type OverviewLoader = (groups: ResourceGroup[]) => Promise<OverviewRow[]>;

const groupHref = (groupId: string | null, path: string) => (groupId ? `/resource-groups/${groupId}/${path}` : null);

async function perGroup<T>(groups: ResourceGroup[], load: (groupId: string) => Promise<T[]>): Promise<T[]> {
    const lists = await Promise.all(groups.map((group) => load(group.id).catch(() => [])));
    return lists.flat();
}

export const loadSites: OverviewLoader = async (groups) =>
    (await perGroup(groups, listSites)).map((site) => ({
        id: site.id,
        name: site.name,
        kind: "Web app",
        status: site.latest?.status ?? null,
        detail: site.domains[0] ?? site.repo_url,
        groupId: site.resource_group_id,
        href: groupHref(site.resource_group_id, `site/${site.id}`),
        createdAt: site.created_at,
    }));

export const loadGateways: OverviewLoader = async (groups) =>
    (await perGroup(groups, listGateways)).map((gateway) => ({
        id: gateway.id,
        name: gateway.name,
        kind: "API gateway",
        status: gateway.status,
        detail: gateway.endpoint,
        groupId: gateway.resource_group_id,
        href: groupHref(gateway.resource_group_id, `gateway/${gateway.id}`),
        createdAt: gateway.created_at,
    }));

export const loadDnsRecords: OverviewLoader = async (groups) =>
    (await perGroup(groups, listDnsRecords)).map((record) => ({
        id: record.id,
        name: record.name,
        kind: `${record.record_type} record`,
        status: null,
        detail: record.value,
        groupId: record.resource_group_id,
        href: groupHref(record.resource_group_id, "settings/general"),
        createdAt: record.created_at,
    }));

export const loadAllResources: OverviewLoader = async (groups) => {
    const [workloads, volumes, buckets, sites, gateways] = await Promise.all([
        listWorkloads(),
        listVolumes(),
        listBuckets(),
        loadSites(groups),
        loadGateways(groups),
    ]);
    const workloadRows = workloads.map((workload) => ({
        id: workload.id,
        name: workload.service_name ?? workload.name,
        kind: workload.runtime_class === "vm" ? "Virtual machine" : "Container",
        status: workload.status,
        detail: workloadDetails(workload),
        groupId: workload.resource_group_id,
        href: groupHref(workload.resource_group_id, `${workload.runtime_class === "vm" ? "vm" : "container"}/${workload.id}`),
        createdAt: workload.created_at,
    }));
    const volumeRows = volumes.map((volume) => ({
        id: volume.id,
        name: volume.name,
        kind: "Volume",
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
        status: bucket.status,
        detail: bucket.quota_max_size ? formatBytes(bucket.quota_max_size) : bucket.global_alias,
        groupId: bucket.resource_group_id,
        href: groupHref(bucket.resource_group_id, ""),
        createdAt: bucket.created_at,
    }));
    return [...workloadRows, ...volumeRows, ...bucketRows, ...sites, ...gateways];
};
