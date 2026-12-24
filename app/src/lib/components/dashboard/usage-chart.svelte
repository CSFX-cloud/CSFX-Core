<script lang="ts">
    import type { UsageHistoryPoint, UsageRange } from "$lib/api/nodes";
    import LineChart from "$lib/components/dashboard/line-chart.svelte";
    import { USAGE_SERIES } from "$lib/utils/dashboard";

    type Props = { history: UsageHistoryPoint[]; range: UsageRange; yMax?: number; label: string };

    let { history, range, yMax = 100, label }: Props = $props();
</script>

<LineChart points={history} series={USAGE_SERIES} {range} {yMax} {label} format={(value) => `${+value.toFixed(1)}%`} />
