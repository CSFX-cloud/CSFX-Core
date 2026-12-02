<script lang="ts">
    import type { Bucket, Volume, Workload } from "$lib/api/resource-groups";
    import SummaryStrip from "$lib/components/design-system/summary-strip.svelte";
    import { pluralize } from "$lib/utils/format";
    import { inventorySize, inventoryUsageItems } from "$lib/utils/inventory-summary";

    type Props = { workloads: Workload[]; volumes: Volume[]; buckets: Bucket[] };

    let { workloads, volumes, buckets }: Props = $props();

    const items = $derived([
        { label: "Resources", value: inventorySize({ workloads, volumes, buckets }), detail: `· ${pluralize(volumes.length, "volume")}, ${pluralize(buckets.length, "bucket")}` },
        ...inventoryUsageItems({ workloads, volumes, buckets }),
    ]);
</script>

<SummaryStrip {items} />
