import type { RolloutHost, RolloutView } from "$lib/api/system";
import type { Tone } from "$lib/utils/dashboard";

export type HostState = "updated" | "updating" | "failed" | "waiting";

export interface RolloutWave {
    index: number;
    label: string;
    hosts: RolloutHost[];
    updated: number;
    state: "done" | "active" | "halted" | "pending";
}

const PERCENT = 100;

export const HOST_STATE_TONES: Record<HostState, Tone | ""> = { updated: "success", updating: "warning", failed: "danger", waiting: "" };
export const HOST_STATE_LABELS: Record<HostState, string> = { updated: "Updated", updating: "Updating", failed: "Failed", waiting: "Waiting" };

export function hostState(rollout: RolloutView, host: RolloutHost): HostState {
    if (host.reported_version === rollout.version) return "updated";
    const admitted = rollout.status === "complete" || host.wave <= rollout.wave;
    if (!admitted) return "waiting";
    const settled = rollout.status === "halted" || host.wave < rollout.wave;
    return settled ? "failed" : "updating";
}

function waveLabel(index: number, sizes: number[], fleet: number): string {
    if (index >= sizes.length) return "Remaining fleet";
    if (index === 0) return "Canary";
    return `${Math.round((sizes[index] / Math.max(fleet, 1)) * PERCENT)}% of nodes`;
}

function waveState(rollout: RolloutView, index: number): RolloutWave["state"] {
    if (rollout.status === "complete" || index < rollout.wave) return "done";
    if (index > rollout.wave) return "pending";
    return rollout.status === "halted" ? "halted" : "active";
}

export function rolloutWaves(rollout: RolloutView): RolloutWave[] {
    const count = Math.max(...rollout.hosts.map((host) => host.wave + 1), rollout.wave_sizes.length);
    return Array.from({ length: count }, (_, index) => {
        const hosts = rollout.hosts.filter((host) => host.wave === index);
        return {
            index,
            label: waveLabel(index, rollout.wave_sizes, rollout.hosts.length),
            hosts,
            updated: hosts.filter((host) => host.reported_version === rollout.version).length,
            state: waveState(rollout, index),
        };
    }).filter((wave) => wave.hosts.length > 0);
}

export function previousVersion(rollout: RolloutView): string | null {
    const counts = new Map<string, number>();
    for (const host of rollout.hosts) {
        if (host.reported_version && host.reported_version !== rollout.version) counts.set(host.reported_version, (counts.get(host.reported_version) ?? 0) + 1);
    }
    return [...counts.entries()].sort((a, b) => b[1] - a[1])[0]?.[0] ?? null;
}
