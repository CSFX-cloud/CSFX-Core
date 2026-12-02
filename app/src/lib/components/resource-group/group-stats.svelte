<script lang="ts">
    import type { Bucket, Volume, Workload } from "$lib/api/resource-groups";
    import SummaryStrip from "$lib/components/design-system/summary-strip.svelte";
    import { formatCapacity, pluralize } from "$lib/utils/format";
    import { isTransientStatus, statusTone } from "$lib/utils/tone";

    const MILLICORES_PER_CORE = 1000;
    const BYTES_PER_GB = 1_073_741_824;
    const ADDRESS_BITS = 32;
    const NETWORK_AND_BROADCAST = 2;

    type Props = { workloads: Workload[]; volumes: Volume[]; buckets: Bucket[]; cidr: string };

    let { workloads, volumes, buckets, cidr }: Props = $props();

    const total = $derived(workloads.length + volumes.length + buckets.length);
    const pending = $derived([...workloads, ...volumes].filter((resource) => isTransientStatus(resource.status)).length);
    const attention = $derived([...workloads, ...volumes].filter((resource) => statusTone(resource.status) === "danger").length);
    const vcpu = $derived(workloads.reduce((sum, workload) => sum + workload.cpu_millicores, 0) / MILLICORES_PER_CORE);
    const memory = $derived(workloads.reduce((sum, workload) => sum + workload.memory_bytes, 0));
    const blockBytes = $derived(volumes.reduce((sum, volume) => sum + volume.size_gb, 0) * BYTES_PER_GB);
    const addresses = $derived(addressCount(cidr));
    const items = $derived([
        { label: "Resources", value: total, detail: `· ${pluralize(volumes.length, "volume")}, ${pluralize(buckets.length, "bucket")}` },
        { label: "Needs attention", value: attention, detail: `· ${pending} pending` },
        { label: "Compute", value: vcpu, detail: `vCPU · ${formatCapacity(memory)}` },
        { label: "Storage", value: formatCapacity(blockBytes), detail: `· ${volumes.length} block, ${buckets.length} object` },
        { label: "Private network", value: cidr, detail: addresses === null ? "" : `· ${addresses} addresses`, mono: true },
    ]);

    function addressCount(value: string): number | null {
        const prefix = Number.parseInt(value.split("/")[1] ?? "", 10);
        if (!Number.isInteger(prefix) || prefix > ADDRESS_BITS - 2) return null;
        return 2 ** (ADDRESS_BITS - prefix) - NETWORK_AND_BROADCAST;
    }
</script>

<SummaryStrip {items} />
