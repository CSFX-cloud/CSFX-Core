<script lang="ts">
    import type { Bucket, Volume, Workload } from "$lib/api/resource-groups";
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

    function addressCount(value: string): number | null {
        const prefix = Number.parseInt(value.split("/")[1] ?? "", 10);
        if (!Number.isInteger(prefix) || prefix > ADDRESS_BITS - 2) return null;
        return 2 ** (ADDRESS_BITS - prefix) - NETWORK_AND_BROADCAST;
    }
</script>

<dl class="rg-sum" aria-label="Summary">
    <div><dt>Resources</dt><dd>{total} <small>&middot; {pluralize(volumes.length, "volume")}, {pluralize(buckets.length, "bucket")}</small></dd></div>
    <div><dt>Needs attention</dt><dd>{attention} <small>&middot; {pending} pending</small></dd></div>
    <div><dt>Compute</dt><dd>{vcpu} <small>vCPU &middot; {formatCapacity(memory)}</small></dd></div>
    <div><dt>Storage</dt><dd>{formatCapacity(blockBytes)} <small>&middot; {volumes.length} block, {buckets.length} object</small></dd></div>
    <div><dt>Private network</dt><dd><span class="rg-sum__mono">{cidr}</span> <small>{addresses === null ? "" : `\u00b7 ${addresses} addresses`}</small></dd></div>
</dl>
