<script lang="ts">
    import type { Bucket, Volume, Workload } from "$lib/api/resource-groups";
    import SummaryStrip from "$lib/components/design-system/summary-strip.svelte";
    import { formatCapacity, formatPercent, pluralize } from "$lib/utils/format";
    import { isTransientStatus, statusTone } from "$lib/utils/tone";

    const MILLICORES_PER_CORE = 1000;
    const PERCENT = 100;
    const BYTES_PER_GB = 1_073_741_824;

    type Props = { workloads: Workload[]; volumes: Volume[]; buckets: Bucket[] };

    let { workloads, volumes, buckets }: Props = $props();

    const total = $derived(workloads.length + volumes.length + buckets.length);
    const pending = $derived([...workloads, ...volumes].filter((resource) => isTransientStatus(resource.status)).length);
    const attention = $derived([...workloads, ...volumes].filter((resource) => statusTone(resource.status) === "danger").length);
    const vcpu = $derived(workloads.reduce((sum, workload) => sum + workload.cpu_millicores, 0) / MILLICORES_PER_CORE);
    const memory = $derived(workloads.reduce((sum, workload) => sum + workload.memory_bytes, 0));
    const blockBytes = $derived(volumes.reduce((sum, volume) => sum + volume.size_gb, 0) * BYTES_PER_GB);
    const cpuUsage = $derived(cpuUsageShare(workloads));
    const storageUsage = $derived(storageUsageShare(workloads));
    const memoryUsed = $derived(workloads.reduce((sum, workload) => sum + (workload.memory_usage_bytes ?? 0), 0));
    const memoryUsage = $derived(memoryUsageShare(workloads));
    const items = $derived([
        { label: "Resources", value: total, detail: `· ${pluralize(volumes.length, "volume")}, ${pluralize(buckets.length, "bucket")}` },
        { label: "Needs attention", value: attention, detail: `· ${pending} pending` },
        { label: "Compute", value: vcpu, detail: `vCPU${cpuUsage === null ? "" : ` · ${formatPercent(cpuUsage * PERCENT)} in use`}`, usage: cpuUsage },
        { label: "Memory", value: formatCapacity(memory), detail: memoryUsage === null ? "allocated" : `· ${formatCapacity(memoryUsed)} in use`, usage: memoryUsage },
        { label: "Storage", value: formatCapacity(blockBytes), detail: `· ${volumes.length} block, ${buckets.length} object`, usage: storageUsage },
    ]);

    function cpuUsageShare(items: Workload[]): number | null {
        const measured = items.filter((workload) => workload.cpu_usage_percent != null);
        const allocated = measured.reduce((sum, workload) => sum + workload.cpu_millicores, 0);
        if (allocated === 0) return null;
        return measured.reduce((sum, workload) => sum + (workload.cpu_usage_percent ?? 0) * workload.cpu_millicores, 0) / allocated / PERCENT;
    }

    function storageUsageShare(items: Workload[]): number | null {
        const mounts = items.flatMap((workload) => workload.volume_usage ?? []);
        const total = mounts.reduce((sum, mount) => sum + mount.total_bytes, 0);
        return total === 0 ? null : mounts.reduce((sum, mount) => sum + mount.used_bytes, 0) / total;
    }

    function memoryUsageShare(items: Workload[]): number | null {
        const measured = items.filter((workload) => workload.memory_usage_bytes != null);
        const allocated = measured.reduce((sum, workload) => sum + workload.memory_bytes, 0);
        if (allocated === 0) return null;
        return measured.reduce((sum, workload) => sum + (workload.memory_usage_bytes ?? 0), 0) / allocated;
    }
</script>

<SummaryStrip {items} />
