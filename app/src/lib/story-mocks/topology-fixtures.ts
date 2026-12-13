import type { Topology, TopologyEdge, TopologyNode } from "$lib/api/topology";
import { sampleNodes } from "./cluster-fixtures";

const MASTER_COUNT = 3;
const WORKER_COUNT = 7;
const STORAGE_COUNT = 3;
const LLM_COUNT = 2;
const AGENT_COUNT = MASTER_COUNT + WORKER_COUNT + STORAGE_COUNT + LLM_COUNT;
const STORAGE_EVERY = 11;
const LLM_EVERY = 13;
const WORKLOAD_COUNT = 64;
const UNSCHEDULED_COUNT = 4;
const VOLUME_STEP = 3;
const OFFLINE_AGENTS = new Set([6, 12]);
const CORDONED_AGENT = 8;
const FAILED_EVERY = 17;
const STOPPED_EVERY = 9;
const RESTARTING_EVERY = 23;
const VM_EVERY = 5;
const BASE_INGRESS_MBPS: Record<string, number> = {
    nginx: 240,
    traefik: 320,
    proxy: 140,
    api: 180,
    grafana: 25,
    minio: 150,
    "ceph-osd": 90,
    vllm: 110,
    ollama: 60,
    search: 45,
    queue: 35,
};
const JITTER_RANGE = 0.5;
const EGRESS_RATIO = 0.55;

const GROUPS = [
    { name: "web-prod", color: "#2dd4bf" },
    { name: "staging", color: "#f59e0b" },
    { name: "data-platform", color: "#60a5fa" },
    { name: "ci", color: "#a78bfa" },
    { name: "observability", color: "#f472b6" },
    { name: "internal-tools", color: "#34d399" },
    { name: "edge", color: "#fb923c" },
    { name: "analytics", color: "#818cf8" },
];

const CONTAINER_IMAGES = [
    ["nginx", "nginx:1.27"],
    ["redis", "redis:7.4"],
    ["postgres", "postgres:16"],
    ["grafana", "grafana/grafana:11"],
    ["prometheus", "prom/prometheus:v2.55"],
    ["traefik", "traefik:v3.2"],
    ["api", "node:22-alpine"],
    ["mongo", "mongo:8"],
    ["queue", "rabbitmq:4"],
    ["search", "elasticsearch:8.15"],
    ["cache", "memcached:1.6"],
    ["proxy", "caddy:2"],
    ["mariadb", "mariadb:11"],
];

const STORAGE_IMAGES = [
    ["minio", "minio/minio:latest"],
    ["ceph-osd", "quay.io/ceph/ceph:v19"],
    ["garage", "dxflrs/garage:v1"],
];

const LLM_IMAGES = [
    ["vllm", "vllm/vllm-openai:v0.6"],
    ["ollama", "ollama/ollama:0.5"],
];

const VM_IMAGES = [
    ["runner", "ubuntu-24.04-cloudimg"],
    ["bastion", "debian-12-cloudimg"],
    ["win", "windows-server-2022"],
    ["lab", "fedora-41-cloudimg"],
    ["router", "alpine-3.20-cloudimg"],
];

const uid = (prefix: string, index: number) => `${prefix}-0000-4000-8000-${String(index).padStart(12, "0")}`;
const percent = (seed: number, base: number, spread: number) => Math.round((base + ((seed * 37) % spread)) * 10) / 10;
const GROUP_PATTERN = [0, 0, 0, 1, 2, 2, 3, 0, 4, 5, 2, 6, 1, 7, 0, 2];
const groupSlotId = (slot: number) => uid("c0de", slot + 1);
const groupId = (index: number) => groupSlotId(GROUP_PATTERN[index % GROUP_PATTERN.length]);

function agentId(index: number): string {
    return index <= sampleNodes.length ? sampleNodes[index - 1].id : uid("7a1d", index);
}

function roleOf(index: number): string {
    if (index <= MASTER_COUNT) return "master";
    if (index <= MASTER_COUNT + WORKER_COUNT) return "worker";
    return index <= MASTER_COUNT + WORKER_COUNT + STORAGE_COUNT ? "storage" : "llm";
}

const ROLE_DETAILS: Record<string, string> = { master: "master", worker: "worker", storage: "storage - 96 TB", llm: "llm - 4x H100" };

function agentNode(index: number): TopologyNode {
    const offline = OFFLINE_AGENTS.has(index);
    return {
        id: agentId(index),
        kind: "agent",
        label: `node-${String(index).padStart(2, "0")}`,
        data: {
            id: agentId(index),
            os_type: "linux",
            role: roleOf(index),
            detail: ROLE_DETAILS[roleOf(index)],
            status: offline ? "offline" : "online",
            ip_address: `203.0.113.${9 + index}`,
            hostname: `node-${String(index).padStart(2, "0")}`,
            agent_version: "0.42.0",
            cordoned: index === CORDONED_AGENT,
            cpu_percent: offline ? null : percent(index, 12, 70),
            memory_percent: offline ? null : percent(index + 3, 25, 60),
            disk_percent: offline ? null : percent(index + 5, 18, 55),
        },
    };
}

function workloadStatus(index: number, hostIndex: number | null): string {
    if (hostIndex === null) return "pending";
    if (OFFLINE_AGENTS.has(hostIndex)) return "unknown";
    if (index % FAILED_EVERY === 0) return "failed";
    if (index % RESTARTING_EVERY === 0) return "restarting";
    return index % STOPPED_EVERY === 0 ? "stopped" : "running";
}

function poolOf(index: number): string[][] {
    if (index % STORAGE_EVERY === 0) return STORAGE_IMAGES;
    if (index % LLM_EVERY === 0) return LLM_IMAGES;
    return index % VM_EVERY === 0 ? VM_IMAGES : CONTAINER_IMAGES;
}

function trafficFor(name: string, status: string): { ingress_mbps: number; egress_mbps: number } {
    const base = status === "running" ? (BASE_INGRESS_MBPS[name] ?? 0) : 0;
    const ingress = Math.round(base * (1 - JITTER_RANGE / 2 + Math.random() * JITTER_RANGE));
    return { ingress_mbps: ingress, egress_mbps: Math.round(ingress * EGRESS_RATIO * (1 - JITTER_RANGE / 2 + Math.random() * JITTER_RANGE)) };
}

function workloadNode(index: number, hostIndex: number | null): TopologyNode {
    const pool = poolOf(index);
    const [name, image] = pool[index % pool.length];
    const id = uid("b10b", index);
    const status = workloadStatus(index, hostIndex);
    return {
        id,
        kind: "workload",
        label: `${name}-${String(index).padStart(2, "0")}`,
        data: {
            id,
            image,
            runtime_class: pool === VM_IMAGES ? "vm" : "container",
            status,
            resource_group_id: groupId(index),
            cpu_percent: percent(index, 2, 60),
            ...trafficFor(name, status),
            memory_bytes: (256 + ((index * 131) % 3840)) * 1024 * 1024,
        },
    };
}

function volumeNode(index: number, workload: TopologyNode | null): TopologyNode {
    const id = uid("v01d", index);
    return {
        id,
        kind: "volume",
        label: workload ? `${workload.label}-data` : `archive-${String(index).padStart(2, "0")}`,
        data: { id, size_gb: 10 + ((index * 7) % 15) * 10, status: workload ? "attached" : "available", resource_group_id: groupId(index) },
    };
}

function hostOf(index: number): number | null {
    if (index > WORKLOAD_COUNT - UNSCHEDULED_COUNT) return null;
    if (index % STORAGE_EVERY === 0) return MASTER_COUNT + WORKER_COUNT + 1 + (index / STORAGE_EVERY) % STORAGE_COUNT;
    if (index % LLM_EVERY === 0) return MASTER_COUNT + WORKER_COUNT + STORAGE_COUNT + 1 + (index / LLM_EVERY) % LLM_COUNT;
    return MASTER_COUNT + 1 + (index % WORKER_COUNT);
}

function buildTopology(): Topology {
    const agents = Array.from({ length: AGENT_COUNT }, (_, offset) => agentNode(offset + 1));
    const workloads = Array.from({ length: WORKLOAD_COUNT }, (_, offset) => workloadNode(offset + 1, hostOf(offset + 1)));
    const attached = workloads.filter((_, offset) => (offset + 1) % VOLUME_STEP === 0 && hostOf(offset + 1) !== null);
    const volumes = attached.map((workload, offset) => volumeNode(offset + 1, workload));
    const spare = [volumeNode(volumes.length + 1, null), volumeNode(volumes.length + 2, null)];
    const groups: TopologyNode[] = GROUPS.map((entry, offset) => ({
        id: groupSlotId(offset),
        kind: "resource_group",
        label: entry.name,
        data: { id: groupSlotId(offset), color: entry.color },
    }));
    const cluster: TopologyNode = { id: "cluster", kind: "cluster", label: "Cluster", data: {} };
    const edges: TopologyEdge[] = [
        ...agents.map((agent) => ({ id: `member:${agent.id}`, source: "cluster", target: agent.id, kind: "member" as const })),
        ...workloads.map((workload, offset) => workloadEdge(workload, hostOf(offset + 1))),
        ...volumes.map((volume, offset) => ({ id: `mounts:${volume.id}`, source: attached[offset].id, target: volume.id, kind: "mounts" as const })),
        ...spare.map((volume) => ({ id: `unattached:${volume.id}`, source: "cluster", target: volume.id, kind: "unattached" as const })),
    ];
    return { nodes: [cluster, ...groups, ...agents, ...workloads, ...volumes, ...spare], edges };
}

function workloadEdge(workload: TopologyNode, hostIndex: number | null): TopologyEdge {
    return hostIndex === null
        ? { id: `unscheduled:${workload.id}`, source: "cluster", target: workload.id, kind: "unscheduled" }
        : { id: `runs:${workload.id}`, source: agentId(hostIndex), target: workload.id, kind: "runs" };
}

export const sampleTopology: Topology = buildTopology();
export const topologyRoutes: Record<string, unknown> = { "/topology": () => buildTopology() };
