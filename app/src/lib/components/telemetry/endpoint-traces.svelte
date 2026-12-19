<script lang="ts">
    import { Waypoints } from "@lucide/svelte";
    import { getTrace, listTraces, type EndpointLatency, type TraceDetail, type TraceSummary } from "$lib/api/telemetry";
    import EmptyState from "$lib/components/design-system/empty-state.svelte";
    import ErrorState from "$lib/components/design-system/error-state.svelte";
    import { formatDuration } from "$lib/utils/telemetry";
    import TraceView from "./trace-view.svelte";

    const SAMPLE_POOL = 200;
    const SAMPLE_COUNT = 5;

    let { endpoint, from, onclose }: { endpoint: EndpointLatency; from: string | undefined; onclose: () => void } = $props();

    let samples = $state<TraceSummary[] | null>(null);
    let activeId = $state<string | null>(null);
    let trace = $state<TraceDetail | null>(null);
    let error = $state<string | null>(null);

    async function loadSamples() {
        try {
            const list = await listTraces({ from, service: endpoint.service, q: endpoint.route, limit: SAMPLE_POOL });
            samples = [...list.traces].sort((a, b) => b.duration_ms - a.duration_ms).slice(0, SAMPLE_COUNT);
            error = null;
            if (samples.length) show(samples[0].trace_id);
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to load traces";
        }
    }

    async function show(traceId: string) {
        activeId = traceId;
        trace = null;
        try {
            trace = await getTrace(traceId);
            error = null;
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to load trace";
        }
    }

    $effect(() => {
        endpoint;
        samples = null;
        loadSamples();
    });
</script>

{#if samples?.length === 0}
    <EmptyState icon={Waypoints} title="No sampled traces" description="No traces were recorded for {endpoint.method} {endpoint.route} in this range.">
        <button class="cx-btn cx-btn--secondary cx-btn--sm" type="button" onclick={onclose}>Close</button>
    </EmptyState>
{:else if error && !samples}
    <ErrorState message={error} onretry={loadSamples} />
{:else}
    <TraceView {trace} {error} onretry={() => activeId && show(activeId)} {onclose}>
        {#snippet toolbar()}
            <div class="cx-segmented" role="group" aria-label="Sampled traces">
                {#each samples ?? [] as sample, index (sample.trace_id)}
                    <button type="button" aria-pressed={activeId === sample.trace_id} onclick={() => show(sample.trace_id)}>
                        {index === 0 ? "Slowest" : `#${index + 1}`} {formatDuration(sample.duration_ms)}
                    </button>
                {/each}
            </div>
        {/snippet}
    </TraceView>
{/if}
