<script lang="ts">
    import { untrack } from "svelte";
    import type { UsageHistoryPoint } from "$lib/api/nodes";
    import type { Workload } from "$lib/api/resource-groups";
    import UsageChart from "$lib/components/dashboard/usage-chart.svelte";
    import SummaryStrip from "$lib/components/design-system/summary-strip.svelte";
    import { chartCeiling, USAGE_SERIES } from "$lib/utils/dashboard";
    import { formatPercent } from "$lib/utils/format";
    import { workloadUsageItems } from "$lib/utils/inventory-summary";

    const SAMPLE_CAPACITY = 60;
    const PERCENT = 100;

    let { workload, kind = "container", history = [] }: { workload: Workload; kind?: string; history?: UsageHistoryPoint[] } = $props();

    let samples = $state<UsageHistoryPoint[]>(untrack(() => history));

    const stopped = $derived(workload.status !== "running");
    const ceiling = $derived(chartCeiling(samples, ["cpu", "memory"]));
    const latest = $derived(samples.length ? samples[samples.length - 1] : null);

    $effect(() => {
        const cpu = workload.cpu_usage_percent;
        const memoryBytes = workload.memory_usage_bytes;
        void workload.stats_updated_at;
        if (cpu === null || memoryBytes === null) return;
        const point: UsageHistoryPoint = {
            bucket: new Date().toISOString(),
            cpu,
            memory: workload.memory_bytes > 0 ? (memoryBytes / workload.memory_bytes) * PERCENT : 0,
            disk: 0,
            rx_bps: 0,
            tx_bps: 0,
        };
        samples = [...untrack(() => samples), point].slice(-SAMPLE_CAPACITY);
    });
</script>

<div class="cx-sections">
    <SummaryStrip items={workloadUsageItems(workload)} label="{kind} usage" />
    <section class="cx-section" aria-labelledby="ct-hist">
        <div class="cx-section__head">
            <div>
                <h2 id="ct-hist">Usage history</h2>
                <p>CPU and memory against what {workload.service_name ?? workload.name} requested</p>
            </div>
            {#if !stopped && samples.length >= 2}
                <div class="db-legend">
                    {#each USAGE_SERIES as series (series.key)}
                        <span><i style="background: {series.color}"></i>{series.label} {formatPercent(latest?.[series.key])}</span>
                    {/each}
                </div>
            {/if}
        </div>
        <div class="cx-surface">
            {#if stopped || samples.length < 2}
                <p class="cx-hint" style="padding: 32px 0; text-align: center">{stopped ? `No stats while the ${kind} is stopped.` : "Collecting samples."}</p>
            {:else}
                <UsageChart history={samples} range="1h" yMax={ceiling} label="CPU and memory of this {kind}" />
            {/if}
        </div>
    </section>
</div>
