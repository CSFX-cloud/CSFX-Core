import type { AlertEvent } from "$lib/api/events";
import type { ClusterStats, HealthHistoryPoint, Node, NodeMetrics } from "$lib/api/nodes";
import { NODE_ID, usageHistory } from "./resource-group-fixtures";

const GIB = 1_073_741_824;
const HOUR_MS = 3_600_000;
const HEALTH_BUCKETS = 7 * 24;
const NOW = Date.now();
const isoAgo = (ms: number) => new Date(NOW - ms).toISOString().slice(0, 19);

const node = (id: string, name: string, ip: string, status: string, role: Node["role"]): Node => ({
    id,
    name,
    hostname: name,
    ip_address: ip,
    os_type: "linux",
    os_version: "Debian 13",
    architecture: "x86_64",
    agent_version: "0.42.0",
    status,
    last_heartbeat: isoAgo(5_000),
    registered_at: isoAgo(90 * 24 * HOUR_MS),
    cordoned: false,
    maintenance_until: null,
    role,
    zone: "default",
    cpu_overcommit_ratio: 1,
    memory_overcommit_ratio: 1,
    disk_overcommit_ratio: 1,
});

export const sampleNodes: Node[] = [
    node(NODE_ID, "node-01", "203.0.113.10", "online", "master"),
    node("5f0c2a9e-3b41-4c8e-9d7a-1e2f3a4b5c6e", "node-02", "203.0.113.11", "online", "worker"),
    node("5f0c2a9e-3b41-4c8e-9d7a-1e2f3a4b5c6f", "node-03", "203.0.113.12", "offline", "worker"),
];

const metrics = (entry: Node, cpu: number | null, memoryUsedGib: number | null): NodeMetrics => ({
    agent_id: entry.id,
    hostname: entry.hostname,
    status: entry.status,
    cpu_usage_percent: cpu,
    memory_total_bytes: memoryUsedGib === null ? null : 64 * GIB,
    memory_used_bytes: memoryUsedGib === null ? null : memoryUsedGib * GIB,
    disk_total_bytes: 2_000 * GIB,
    disk_used_bytes: 740 * GIB,
});

export const sampleClusterStats: ClusterStats = {
    node_count: sampleNodes.length,
    online_count: 2,
    total_cpu_cores: 64,
    avg_cpu_usage_percent: 41,
    total_memory_bytes: 128 * GIB,
    used_memory_bytes: 71 * GIB,
    total_disk_bytes: 4_000 * GIB,
    used_disk_bytes: 1_480 * GIB,
    nodes: [metrics(sampleNodes[0], 48, 39), metrics(sampleNodes[1], 34, 32), metrics(sampleNodes[2], null, null)],
};

export const sampleHealthHistory: HealthHistoryPoint[] = Array.from({ length: HEALTH_BUCKETS }, (_, index) => ({
    bucket: isoAgo((HEALTH_BUCKETS - index) * HOUR_MS),
    online_count: index === HEALTH_BUCKETS - 1 ? 2 : 3,
}));

const event = (overrides: Partial<AlertEvent>): AlertEvent => ({
    id: crypto.randomUUID(),
    agent_id: sampleNodes[2].id,
    event_type: "node_offline",
    affected_workloads: null,
    duration_ms: null,
    created_at: isoAgo(12 * 60_000),
    severity: "critical",
    status: "open",
    resolved_at: null,
    message: "node-03 stopped sending heartbeats",
    ...overrides,
});

export const sampleEvents: AlertEvent[] = [
    event({}),
    event({ agent_id: sampleNodes[0].id, event_type: "high_memory", severity: "warning", created_at: isoAgo(2 * HOUR_MS), message: "Memory above 85 percent on node-01" }),
    event({ agent_id: sampleNodes[0].id, event_type: "high_disk", severity: "critical", created_at: isoAgo(40 * 60_000), message: "SMART reports /dev/sda failing with 48 reallocated sectors" }),
    event({ agent_id: sampleNodes[0].id, event_type: "high_cpu", severity: "warning", status: "resolved", resolved_at: isoAgo(20 * HOUR_MS), created_at: isoAgo(22 * HOUR_MS), message: "CPU above 90 percent for 10 minutes" }),
    event({ agent_id: sampleNodes[1].id, event_type: "node_online", severity: "info", status: "resolved", resolved_at: isoAgo(HOUR_MS), created_at: isoAgo(5 * HOUR_MS), message: "node-02 is back online" }),
];

export const clusterRoutes: Record<string, unknown> = {
    "/agents": sampleNodes,
    "/system/stats": sampleClusterStats,
    "/system/stats/history": sampleHealthHistory,
    "/system/stats/usage": usageHistory(),
    "/events": (url: URL) =>
        sampleEvents
            .filter((entry) => !url.searchParams.has("agent_id") || entry.agent_id === url.searchParams.get("agent_id"))
            .filter((entry) => !url.searchParams.has("status") || entry.status === url.searchParams.get("status")),
};
