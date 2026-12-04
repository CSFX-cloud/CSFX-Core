import type { Bucket, Volume, Workload } from "$lib/api/resource-groups";
import type { SummaryItem } from "$lib/components/design-system/summary-strip.svelte";
import { formatBytes, formatCapacity, formatPercent } from "$lib/utils/format";
import { statusTone } from "$lib/utils/tone";

const MILLICORES_PER_CORE = 1000;
const PERCENT = 100;
const BYTES_PER_GB = 1_073_741_824;

export interface ResourceInventory {
    workloads: Workload[];
    volumes: Volume[];
    buckets: Bucket[];
}

export const inventoryStatuses = (inventory: ResourceInventory) => [...inventory.workloads, ...inventory.volumes].map((resource) => resource.status);

export const inventorySize = (inventory: ResourceInventory) => inventory.workloads.length + inventory.volumes.length + inventory.buckets.length;

const sum = <T>(items: T[], value: (item: T) => number) => items.reduce((total, item) => total + value(item), 0);

function cpuUsageShare(workloads: Workload[]): number | null {
    const measured = workloads.filter((workload) => workload.cpu_usage_percent != null);
    const allocated = sum(measured, (workload) => workload.cpu_millicores);
    if (allocated === 0) return null;
    return sum(measured, (workload) => (workload.cpu_usage_percent ?? 0) * workload.cpu_millicores) / allocated / PERCENT;
}

function memoryUsageShare(workloads: Workload[]): number | null {
    const measured = workloads.filter((workload) => workload.memory_usage_bytes != null);
    const allocated = sum(measured, (workload) => workload.memory_bytes);
    if (allocated === 0) return null;
    return sum(measured, (workload) => workload.memory_usage_bytes ?? 0) / allocated;
}

function storageUsageShare(workloads: Workload[]): number | null {
    const mounts = workloads.flatMap((workload) => workload.volume_usage ?? []);
    const total = sum(mounts, (mount) => mount.total_bytes);
    return total === 0 ? null : sum(mounts, (mount) => mount.used_bytes) / total;
}

export function attentionItem(statuses: string[]): SummaryItem {
    const tones = statuses.map(statusTone);
    const failed = tones.filter((tone) => tone === "danger").length;
    const pending = tones.filter((tone) => tone === "warning").length;
    return { label: "Needs attention", value: failed + pending, detail: `· ${failed} failed, ${pending} pending` };
}

function computeItem(workloads: Workload[]): SummaryItem {
    const usage = cpuUsageShare(workloads);
    return { label: "Compute", value: sum(workloads, (workload) => workload.cpu_millicores) / MILLICORES_PER_CORE, detail: `vCPU${usage === null ? "" : ` · ${formatPercent(usage * PERCENT)} in use`}`, usage };
}

function memoryItem(workloads: Workload[]): SummaryItem {
    const usage = memoryUsageShare(workloads);
    const used = sum(workloads, (workload) => workload.memory_usage_bytes ?? 0);
    return { label: "Memory", value: formatCapacity(sum(workloads, (workload) => workload.memory_bytes)), detail: usage === null ? "allocated" : `· ${formatCapacity(used)} in use`, usage };
}

export function inventoryUsageItems({ workloads, volumes, buckets }: ResourceInventory): SummaryItem[] {
    return [
        attentionItem(inventoryStatuses({ workloads, volumes, buckets })),
        computeItem(workloads),
        memoryItem(workloads),
        { label: "Storage", value: formatCapacity(sum(volumes, (volume) => volume.size_gb) * BYTES_PER_GB), detail: `· ${volumes.length} block, ${buckets.length} object`, usage: storageUsageShare(workloads) },
    ];
}

export function workloadUsageItems(workload: Workload): SummaryItem[] {
    const storageUsage = storageUsageShare([workload]);
    return [
        computeItem([workload]),
        memoryItem([workload]),
        { label: "Disk", value: formatCapacity(workload.disk_bytes), detail: storageUsage === null ? "allocated" : `· ${formatPercent(storageUsage * PERCENT)} in use`, usage: storageUsage },
        { label: "Network", value: formatBytes(workload.network_rx_bytes), detail: `in · ${formatBytes(workload.network_tx_bytes)} out` },
        { label: "Restarts", value: workload.restart_count, detail: workload.max_restarts == null ? `· ${workload.restart_policy}` : `· of ${workload.max_restarts} allowed` },
    ];
}
