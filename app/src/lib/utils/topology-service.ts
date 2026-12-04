import { knownWorkloadIcon } from "$lib/utils/image-icon";

const AGENT_SERVICES: Record<string, string> = {
    master: "kubernetes",
    worker: "virtual-machines",
    storage: "block-storage",
    llm: "machine-learning",
};

const FIXED_SERVICES: Record<string, string> = {
    cluster: "virtual-network",
    unassigned: "queues",
    internet: "web-apps",
    volume: "block-storage",
};

export function topologyService(type: string, data: Record<string, unknown>): string {
    if (type === "agent") return AGENT_SERVICES[String(data.role)] ?? "virtual-machines";
    if (type === "workload") return data.runtime_class === "vm" ? "virtual-machines" : "docker-containers";
    return FIXED_SERVICES[type] ?? "virtual-network";
}

export function topologyBrand(type: string, data: Record<string, unknown>): string | null {
    if (type !== "workload") return null;
    return knownWorkloadIcon(String(data.image ?? ""), String(data.runtime_class ?? ""));
}
