import type { DiskInfo, Node, NodeMetricsLatest } from "$lib/api/nodes";
import { sampleNodes } from "./cluster-fixtures";

const GIB = 1_073_741_824;
const TIB = 1_024 * GIB;
const DAY_SECONDS = 86_400;
const BASE_RX_BYTES = 8_400 * GIB;
const BASE_TX_BYTES = 3_100 * GIB;
const NODE_ACTIONS = ["power", "name", "zone", "drain", "cordon", "uncordon", "maintenance"];

const smart = (health: string, temperature: number, hours: number): DiskInfo["smart"] => ({
    health,
    power_on_hours: hours,
    temperature_celsius: temperature,
    reallocated_sectors: health === "failing" ? 48 : 0,
});

export const sampleDisks: DiskInfo[] = [
    { device: "/dev/nvme0n1", model: "Samsung PM9A3 1.92TB", media_type: "nvme", total_bytes: 1_920 * GIB, used_bytes: 612 * GIB, mount_point: "/", smart: smart("healthy", 41, 11_240) },
    { device: "/dev/nvme1n1", model: "Samsung PM9A3 1.92TB", media_type: "nvme", total_bytes: 1_920 * GIB, used_bytes: 1_402 * GIB, mount_point: "/var/lib/csfx", smart: smart("healthy", 44, 11_238) },
    { device: "/dev/sda", model: "Seagate Exos X18", media_type: "hdd", total_bytes: 16 * TIB, used_bytes: 14.9 * TIB, mount_point: "/srv/backup", smart: smart("failing", 52, 31_870) },
    { device: "/dev/sdb", model: null, media_type: "ssd", total_bytes: 480 * GIB, used_bytes: 22 * GIB, mount_point: null, smart: null },
];

function latestMetrics(node: Node): () => NodeMetricsLatest {
    let tick = 0;
    return () => {
        tick += 1;
        const cpu = 38 + 18 * Math.sin(tick / 3) + (tick % 4) * 3;
        const memoryUsed = (39 + 3 * Math.sin(tick / 5)) * GIB;
        return {
            id: `${node.id}-${tick}`,
            agent_id: node.id,
            timestamp: new Date().toISOString(),
            cpu_model: "AMD EPYC 7443P 24-Core Processor",
            cpu_cores: 24,
            cpu_threads: 48,
            cpu_usage_percent: cpu,
            memory_total_bytes: 64 * GIB,
            memory_used_bytes: memoryUsed,
            memory_usage_percent: null,
            disk_total_bytes: 2_000 * GIB,
            disk_used_bytes: 740 * GIB,
            disk_usage_percent: null,
            network_rx_bytes: BASE_RX_BYTES + tick * (11_000_000 + 7_000_000 * Math.sin(tick / 2)),
            network_tx_bytes: BASE_TX_BYTES + tick * (4_500_000 + 2_500_000 * Math.cos(tick / 3)),
            os_name: "Debian GNU/Linux",
            os_version: node.os_version,
            kernel_version: "6.12.9-amd64",
            hostname: node.hostname,
            uptime_seconds: 23 * DAY_SECONDS + tick * 5,
        };
    };
}

const nodeRoutes = (node: Node, disks: DiskInfo[]): [string, unknown][] => [
    [`/agents/${node.id}`, node],
    [`/agents/${node.id}/metrics/latest`, latestMetrics(node)],
    [`/agents/${node.id}/disks`, disks],
    ...NODE_ACTIONS.map((action): [string, unknown] => [`/agents/${node.id}/${action}`, null]),
];

export function nodeDetailRoutes(nodes: Node[] = sampleNodes, disks: DiskInfo[] = sampleDisks): Record<string, unknown> {
    return Object.fromEntries(nodes.flatMap((node) => nodeRoutes(node, disks)));
}
