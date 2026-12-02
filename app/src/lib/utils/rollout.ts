import type { Workload } from "$lib/api/resource-groups";

export const ROLLOUT_STEPS = ["Pull image", "Start replica", "Health check", "Shift traffic", "Drain old version"];

const FULL_SHARE = 100;
const SPLIT_SHARE = 50;
const PULL_STATUSES = new Set(["pending", "scheduled", "pulling"]);
const START_STATUSES = new Set(["starting", "creating"]);
const SHIFT_STEP = 3;
const DRAIN_STEP = 4;

export function rolloutStep(next: Workload, previous: Workload): number {
    if (previous.retire_after) return DRAIN_STEP;
    if (next.status === "running") return SHIFT_STEP;
    if (PULL_STATUSES.has(next.status)) return 0;
    return START_STATUSES.has(next.status) ? 1 : 2;
}

export function nextTrafficShare(next: Workload, previous: Workload): number {
    if (previous.retire_after) return FULL_SHARE;
    return next.status === "running" ? SPLIT_SHARE : 0;
}

export function imageTag(image: string): string {
    return image.split(":")[1] ?? "latest";
}
