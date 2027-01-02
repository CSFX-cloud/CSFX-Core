import type { ClusterStats, Node, NodeMetrics } from "$lib/api/nodes";
import type { SummaryItem } from "$lib/components/design-system/summary-strip.svelte";
import { formatCapacity, formatPercent } from "$lib/utils/format";

export const ZONE_PATTERN = /^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$/;
export const ZONE_HINT = "Lowercase letters, digits and hyphens, for example eu-central-1a.";

export type SortColumn = "hostname" | "status" | "cpu" | "memory" | "disk";

const PERCENT = 100;
const MINUTE_MS = 60_000;
const MINUTES_PER_HOUR = 60;
const HEARTBEAT_LENGTH = 16;

export function ratio(used: number | null | undefined, total: number | null | undefined): number | null {
    if (used == null || !total) return null;
    return (used / total) * PERCENT;
}

export function memoryPercent(metrics: NodeMetrics | undefined): number | null {
    return ratio(metrics?.memory_used_bytes, metrics?.memory_total_bytes);
}

export function diskPercent(metrics: NodeMetrics | undefined): number | null {
    return ratio(metrics?.disk_used_bytes, metrics?.disk_total_bytes);
}

export function sortValue(node: Node, metrics: NodeMetrics | undefined, column: SortColumn): number | string {
    switch (column) {
        case "hostname":
            return node.name.toLowerCase();
        case "status":
            return node.status.toLowerCase();
        case "cpu":
            return metrics?.cpu_usage_percent ?? -1;
        case "memory":
            return memoryPercent(metrics) ?? -1;
        case "disk":
            return diskPercent(metrics) ?? -1;
    }
}

export function matchesStatus(node: Node, status: string): boolean {
    return status === "" || node.status.toLowerCase() === status;
}

const share = (percent: number | null) => (percent === null ? null : percent / PERCENT);

export function clusterSummaryItems(stats: ClusterStats): SummaryItem[] {
    const memory = ratio(stats.used_memory_bytes, stats.total_memory_bytes);
    const disk = ratio(stats.used_disk_bytes, stats.total_disk_bytes);
    return [
        { label: "Nodes online", value: stats.online_count, detail: `of ${stats.node_count} · ${stats.node_count - stats.online_count} offline` },
        { label: "Compute", value: stats.total_cpu_cores, detail: `vCPU · ${formatPercent(stats.avg_cpu_usage_percent)} in use`, usage: share(stats.avg_cpu_usage_percent) },
        { label: "Memory", value: formatCapacity(stats.used_memory_bytes), detail: `of ${formatCapacity(stats.total_memory_bytes)}`, usage: share(memory) },
        { label: "Disk", value: formatCapacity(stats.used_disk_bytes), detail: `of ${formatCapacity(stats.total_disk_bytes)}`, usage: share(disk) },
    ];
}

export function matchesQuery(node: Node, query: string): boolean {
    const needle = query.trim().toLowerCase();
    if (!needle) return true;
    return node.name.toLowerCase().includes(needle) || node.hostname.toLowerCase().includes(needle) || (node.ip_address ?? "").includes(needle);
}

export function isInMaintenance(node: Node): boolean {
    return node.maintenance_until !== null && new Date(node.maintenance_until).getTime() > Date.now();
}

export function maintenanceLabel(maintenanceUntil: string): string {
    const remaining = new Date(maintenanceUntil).getTime() - Date.now();
    if (remaining <= 0) return "";
    const totalMinutes = Math.ceil(remaining / MINUTE_MS);
    const hours = Math.floor(totalMinutes / MINUTES_PER_HOUR);
    const minutes = totalMinutes % MINUTES_PER_HOUR;
    return hours > 0 ? `${hours}h ${minutes}m left` : `${minutes}m left`;
}

export function formatHeartbeat(value: string | null): string {
    return value ? value.slice(0, HEARTBEAT_LENGTH).replace("T", " ") : "never";
}

export function nodesCsv(nodes: Node[], metricsById: Map<string, NodeMetrics>): string {
    const header = ["ID", "Name", "Hostname", "IP", "OS", "Architecture", "Status", "CPU %", "Memory %", "Disk %", "Heartbeat"];
    const rows = nodes.map((node) => {
        const metrics = metricsById.get(node.id);
        return [
            node.id,
            node.name,
            node.hostname,
            node.ip_address ?? "",
            `${node.os_type} ${node.os_version}`,
            node.architecture,
            node.status,
            metrics?.cpu_usage_percent?.toFixed(1) ?? "",
            memoryPercent(metrics)?.toFixed(1) ?? "",
            diskPercent(metrics)?.toFixed(1) ?? "",
            node.last_heartbeat ?? "",
        ];
    });
    return [header, ...rows].map((row) => row.map((cell) => `"${String(cell).replace(/"/g, '""')}"`).join(",")).join("\n");
}
