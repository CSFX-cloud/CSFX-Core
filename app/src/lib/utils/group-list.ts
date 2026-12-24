import { listBuckets, listResourceGroups, listVolumes, listWorkloads, userOwned, type ResourceGroup } from "$lib/api/resource-groups";
import { ATTENTION_OPTION } from "$lib/components/design-system/filter-select.svelte";
import type { SummaryItem } from "$lib/components/design-system/summary-strip.svelte";
import { pluralize } from "$lib/utils/format";
import { groupHealth, type GroupHealth } from "$lib/utils/group-health";
import { inventorySize, inventoryStatuses, inventoryUsageItems, type ResourceInventory } from "$lib/utils/inventory-summary";
import { isAttentionTone } from "$lib/utils/tone";

export interface GroupListRow {
    group: ResourceGroup;
    inventory: ResourceInventory;
    health: GroupHealth;
}

export interface GroupList {
    rows: GroupListRow[];
    complete: boolean;
}

export interface GroupListFilters {
    query: string;
    health: string;
    pinned: string;
}

export const HEALTH_OPTIONS = [
    ATTENTION_OPTION,
    { value: "success", label: "Healthy", tone: "success" as const },
    { value: "warning", label: "Pending", tone: "warning" as const },
    { value: "danger", label: "Failing", tone: "danger" as const },
    { value: "idle", label: "Empty or idle", tone: "" as const },
];

const healthKey = (health: GroupHealth) => health.tone || "idle";

const matchesHealth = (health: GroupHealth, filter: string) => (filter === ATTENTION_OPTION.value ? isAttentionTone(health.tone) : healthKey(health) === filter);

const settledList = <T>(result: PromiseSettledResult<T[]>): T[] => (result.status === "fulfilled" ? result.value : []);

const ofGroup = <T extends { resource_group_id: string | null }>(items: T[], groupId: string) => items.filter((item) => item.resource_group_id === groupId);

export function groupRow(group: ResourceGroup, all: ResourceInventory): GroupListRow {
    const inventory = { workloads: ofGroup(all.workloads, group.id), volumes: ofGroup(all.volumes, group.id), buckets: ofGroup(all.buckets, group.id) };
    return { group, inventory, health: groupHealth(group.status, inventoryStatuses(inventory)) };
}

export async function loadGroupList(): Promise<GroupList> {
    const [groups, lists] = await Promise.all([listResourceGroups(), Promise.allSettled([listWorkloads().then(userOwned), listVolumes().then(userOwned), listBuckets()])]);
    const [workloads, volumes, buckets] = lists;
    const all = { workloads: settledList(workloads), volumes: settledList(volumes), buckets: settledList(buckets) };
    return { rows: groups.map((group) => groupRow(group, all)), complete: lists.every((result) => result.status === "fulfilled") };
}

export function visibleGroupRows(rows: GroupListRow[], filters: GroupListFilters): GroupListRow[] {
    const needle = filters.query.trim().toLowerCase();
    return rows
        .filter(
            ({ group, health }) =>
                group.name.toLowerCase().includes(needle) &&
                (filters.health === "" || matchesHealth(health, filters.health)) &&
                (filters.pinned === "" || String(group.pinned) === filters.pinned),
        )
        .sort((a, b) => Number(b.group.pinned) - Number(a.group.pinned) || a.group.name.localeCompare(b.group.name));
}

export function summarizeGroups(rows: GroupListRow[]): SummaryItem[] {
    const inventories = rows.map((row) => row.inventory);
    const all = {
        workloads: inventories.flatMap((inventory) => inventory.workloads),
        volumes: inventories.flatMap((inventory) => inventory.volumes),
        buckets: inventories.flatMap((inventory) => inventory.buckets),
    };
    return [{ label: "Groups", value: rows.length, detail: `· ${pluralize(inventorySize(all), "resource")}` }, ...inventoryUsageItems(all)];
}
