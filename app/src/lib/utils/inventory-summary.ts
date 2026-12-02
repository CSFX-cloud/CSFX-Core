import type { Bucket, Volume, Workload } from "$lib/api/resource-groups";
import type { SummaryItem } from "$lib/components/design-system/summary-strip.svelte";
import { formatCapacity, formatPercent } from "$lib/utils/format";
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

export function inventoryUsageItems({ workloads, volumes, buckets }: ResourceInventory): SummaryItem[] {
    const cpuUsage = cpuUsageShare(workloads);
    const memoryUsage = memoryUsageShare(workloads);
    const memoryUsed = sum(workloads, (workload) => workload.memory_usage_bytes ?? 0);
    return [
        attentionItem(inventoryStatuses({ workloads, volumes, buckets })),
        { label: "Compute", value: sum(workloads, (workload) => workload.cpu_millicores) / MILLICORES_PER_CORE, detail: `vCPU${cpuUsage === null ? "" : ` · ${formatPercent(cpuUsage * PERCENT)} in use`}`, usage: cpuUsage },
        { label: "Memory", value: formatCapacity(sum(workloads, (workload) => workload.memory_bytes)), detail: memoryUsage === null ? "allocated" : `· ${formatCapacity(memoryUsed)} in use`, usage: memoryUsage },
        { label: "Storage", value: formatCapacity(sum(volumes, (volume) => volume.size_gb) * BYTES_PER_GB), detail: `· ${volumes.length} block, ${buckets.length} object`, usage: storageUsageShare(workloads) },
    ];
}
