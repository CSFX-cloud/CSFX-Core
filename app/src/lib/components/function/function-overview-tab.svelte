<script lang="ts">
    import { auth } from "$lib/auth/store.svelte";
    import { getFunctionMetrics, type FunctionMetrics } from "$lib/api/functions";
    import SummaryStrip from "$lib/components/design-system/summary-strip.svelte";
    import { formatMilliseconds } from "$lib/utils/functions";
    import InvocationChart from "./invocation-chart.svelte";

    const RANGES = [
        { hours: 1, label: "1h" },
        { hours: 24, label: "24h" },
        { hours: 168, label: "7d" },
    ];
    const WIDE_RANGE_HOURS = 168;
    const PERCENT = 100;

    let { rgId, functionId }: { rgId: string; functionId: string } = $props();

    let hours = $state(24);
    let metrics = $state<FunctionMetrics | null>(null);
    let error = $state<string | null>(null);

    const share = (count: number, total: number) => `${total === 0 ? 0 : Math.round((count / total) * PERCENT)}%`;
    const summary = $derived.by(() => {
        if (!metrics) return [];
        const { totals } = metrics;
        return [
            { label: "Invocations", value: totals.invocations.toLocaleString(), detail: totals.throttled ? `${totals.throttled} throttled` : "" },
            { label: "Errors", value: totals.errors.toLocaleString(), detail: share(totals.errors, totals.invocations) },
            { label: "Average duration", value: formatMilliseconds(totals.average_ms), detail: `p95 ${formatMilliseconds(totals.p95_ms)}` },
            { label: "Cold starts", value: totals.cold_starts.toLocaleString(), detail: share(totals.cold_starts, totals.invocations) },
            { label: "Compute", value: totals.gb_seconds.toFixed(1), detail: "GB-seconds" },
        ];
    });

    async function load(range: number) {
        try {
            const loaded = await getFunctionMetrics(rgId, functionId, range);
            if (range === hours) metrics = loaded;
            error = null;
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to load metrics";
        }
    }

    $effect(() => {
        if (auth.user) load(hours);
    });
</script>

<div class="cx-sections">
    <div class="cx-toolbar">
        <div class="cx-segmented" role="group" aria-label="Time range">
            {#each RANGES as range (range.hours)}
                <button type="button" aria-pressed={hours === range.hours} onclick={() => (hours = range.hours)}>{range.label}</button>
            {/each}
        </div>
    </div>
    {#if error}<p class="cx-hint cx-hint--error" role="alert">{error}</p>{/if}
    {#if metrics}
        <SummaryStrip items={summary} label="Function metrics" />
        <section class="cx-section" aria-labelledby="fn-chart">
            <div class="cx-section__head"><div><h2 id="fn-chart">Invocations</h2><p>Every call, including tests, schedules and queued calls.</p></div></div>
            {#if metrics.totals.invocations === 0}
                <p class="cx-hint">The function was not called in this period.</p>
            {:else}
                <InvocationChart points={metrics.series} wideRange={metrics.hours === WIDE_RANGE_HOURS} />
            {/if}
        </section>
    {:else if !error}
        <div class="db-skeleton sv-skeleton" aria-hidden="true"></div>
    {/if}
</div>
