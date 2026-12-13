import type { Bucket, ResourceGroup, Volume, Workload } from "$lib/api/resource-groups";
import { groupRow } from "$lib/utils/group-list";
import { allResourcesApiRoutes, allRunning, created, groupRoutes } from "./all-resources-fixtures";
import { storyApiRoutes } from "./api-mock";
import { bucket, resourceGroup, sampleGroups, sampleUsers, volume, workload } from "./resource-group-fixtures";

const SUGGESTED_CIDR = "10.44.0.0/24";

const [webProd, analytics, staging] = sampleGroups;

export const listGroups: ResourceGroup[] = [
    webProd,
    { ...analytics, description: "Data pipelines and reporting", internal_cidr: "10.43.0.0/24" },
    { ...staging, description: "Pre-release environment", internal_cidr: "10.41.0.0/24" },
    resourceGroup({ name: "sandbox", icon: "mdi:test-tube", color: "#64748b", internal_cidr: "10.40.0.0/24" }),
];

const stagingId = staging.id;

const listWorkloads = [
    ...(allResourcesApiRoutes["/workloads"] as Workload[]),
    workload({ name: "web", image: "nginx:alpine", resource_group_id: stagingId }),
    workload({ name: "api", image: "node:22-alpine", cpu_millicores: 500, memory_bytes: 536_870_912, resource_group_id: stagingId }),
];
const listVolumes = [...(allResourcesApiRoutes["/volumes"] as Volume[]), volume({ name: "staging-db", status: "attached", resource_group_id: stagingId })];
const listBuckets = [...(allResourcesApiRoutes["/buckets"] as Bucket[]), bucket({ name: "staging-assets", global_alias: "staging-assets-e5f6", resource_group_id: stagingId })];

const byGroup = <T extends { resource_group_id: string | null }>(items: T[]) =>
    Object.fromEntries(listGroups.map((group) => [group.id, items.filter((item) => item.resource_group_id === group.id)]));

export const groupListApiRoutes: Record<string, unknown> = {
    ...storyApiRoutes,
    "/resource-groups": listGroups,
    "/resource-groups/suggest-cidr": { internal_cidr: SUGGESTED_CIDR },
    "/workloads": listWorkloads,
    "/volumes": listVolumes,
    "/buckets": listBuckets,
    ...groupRoutes("workloads", byGroup(listWorkloads), listGroups),
    ...groupRoutes("volumes", byGroup(listVolumes), listGroups),
    ...groupRoutes("buckets", byGroup(listBuckets), listGroups),
    ...groupRoutes("gateways", {}, listGroups),
    "/organization/users": allResourcesApiRoutes["/organization/users"],
    "/logs": { entries: listGroups.slice(0, 3).map((group, index) => created(group.id, index, "resource_group.create")), total: 3, has_more: false },
};

export const healthyGroupListApiRoutes: Record<string, unknown> = { ...groupListApiRoutes, "/workloads": allRunning(listWorkloads) };

export const emptyGroupListApiRoutes: Record<string, unknown> = { ...groupListApiRoutes, "/resource-groups": [], "/workloads": [], "/volumes": [], "/buckets": [] };

const withoutRoute = (path: string) => Object.fromEntries(Object.entries(groupListApiRoutes).filter(([key]) => key !== path));

export const failingGroupListApiRoutes = withoutRoute("/resource-groups");

export const partialGroupListApiRoutes = withoutRoute("/volumes");

const inventory = { workloads: listWorkloads, volumes: listVolumes, buckets: listBuckets };

export const sampleGroupListRows = listGroups.map((group) => groupRow(group, inventory));

export const sampleGroupListOwners = new Map(listGroups.slice(0, 3).map((group, index) => [group.id, sampleUsers[index].username]));
