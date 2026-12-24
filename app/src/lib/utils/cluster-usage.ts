import type { UsageHistoryPoint } from "$lib/api/nodes";
import type { Workload } from "$lib/api/resource-groups";

const MILLICORES_PER_CORE = 1000;

export interface ClusterUsage {
    cores: number;
    cpuPercent: number | null;
    memoryBytes: number | null;
    memoryCapacity: number;
}

function sum(values: (number | null)[]): number | null {
    const measured = values.filter((value) => value !== null);
    return measured.length ? measured.reduce((total, value) => total + value, 0) : null;
}

export function totalUsage(machines: Workload[]): ClusterUsage {
    const cores = machines.reduce((total, machine) => total + machine.cpu_millicores, 0) / MILLICORES_PER_CORE;
    const busy = sum(machines.map((machine) => machine.cpu_usage_percent));
    return {
        cores,
        cpuPercent: busy === null ? null : busy / cores,
        memoryBytes: sum(machines.map((machine) => machine.memory_usage_bytes)),
        memoryCapacity: machines.reduce((total, machine) => total + machine.memory_bytes, 0),
    };
}

export const machineUsage = (machine: Workload) => totalUsage([machine]);

export function usagePoint(machines: Workload[]): UsageHistoryPoint | null {
    const { cpuPercent, memoryBytes, memoryCapacity } = totalUsage(machines);
    if (cpuPercent === null || memoryBytes === null) return null;
    return { bucket: new Date().toISOString(), cpu: cpuPercent, memory: (memoryBytes / memoryCapacity) * 100, disk: 0, rx_bps: 0, tx_bps: 0 };
}
