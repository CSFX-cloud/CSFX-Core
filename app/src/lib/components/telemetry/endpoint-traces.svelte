<script lang="ts">
    import { getTrace, listTraces, type EndpointLatency, type TraceDetail, type TraceSummary } from "$lib/api/telemetry";
    import { formatDuration } from "$lib/utils/telemetry";
    import TraceView from "./trace-view.svelte";

    const SAMPLE_POOL = 200;
    const SAMPLE_COUNT = 5;

    type Props = { endpoint: EndpointLatency; groupId: string; from: string | undefined; onclose: () => void };

    let { endpoint, groupId, from, onclose }: Props = $props();

    let samples = $state<TraceSummary[]>([]);
    let activeId = $state<string | null>(null);
    let trace = $state<TraceDetail | null>(null);
    let error = $state<string | null>(null);
    let empty = $state<string | null>(null);

    const label = $derived(`${endpoint.method} ${endpoint.route}`);

    async function loadSamples() {
        try {
            const list = await listTraces({ resource_group_id: groupId || undefined, from, service: endpoint.service, q: endpoint.route, limit: SAMPLE_POOL });
            samples = [...list.traces].sort((a, b) => b.duration_ms - a.duration_ms).slice(0, SAMPLE_COUNT);
            error = null;
            empty = samples.length ? null : `No traces were recorded for ${label} in this range.`;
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
        loadSamples();
    });
</script>

<TraceView {trace} {error} {empty} title={label} subtitle={endpoint.service} onretry={() => (activeId ? show(activeId) : loadSamples())} {onclose}>
    {#snippet toolbar()}
        {#if samples.length}
            <div class="cx-segmented" role="group" aria-label="Sampled traces">
                {#each samples as sample, index (sample.trace_id)}
                    <button type="button" aria-pressed={activeId === sample.trace_id} onclick={() => show(sample.trace_id)}>
                        {index === 0 ? "Slowest" : `#${index + 1}`} {formatDuration(sample.duration_ms)}
                    </button>
                {/each}
            </div>
        {/if}
    {/snippet}
</TraceView>
