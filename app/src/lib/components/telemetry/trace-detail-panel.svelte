<script lang="ts">
    import { X } from "@lucide/svelte";
    import type { Span, TraceDetail } from "$lib/api/telemetry";
    import CopyableId from "$lib/components/design-system/copyable-id.svelte";
    import ErrorState from "$lib/components/design-system/error-state.svelte";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import { formatDuration } from "$lib/utils/telemetry";
    import TraceWaterfall from "./trace-waterfall.svelte";

    type Props = { trace: TraceDetail | null; error: string | null; onretry: () => void; onclose: () => void };

    let { trace, error, onretry, onclose }: Props = $props();

    let selectedSpanId = $state<string | null>(null);

    const selectedSpan = $derived(trace?.spans.find((span) => span.span_id === selectedSpanId) ?? null);
    const spanRows = (span: Span): [string, string][] => [
        ["Service", span.service],
        ["Kind", span.kind],
        ["Start", `+${formatDuration(span.offset_ms)}`],
        ["Duration", formatDuration(span.duration_ms)],
        ...Object.entries(span.attributes),
    ];

    $effect(() => {
        trace?.trace_id;
        selectedSpanId = null;
    });
</script>

<aside class="cx-surface db-rail-detail db-rail-detail--sticky" aria-label="Trace">
    <div class="cx-section">
        <div class="cx-section__head">
            <div>
                <h2>{trace?.root_name ?? "Trace"}</h2>
                <p>{trace ? new Date(trace.started_at).toLocaleString() : "Loading"}</p>
            </div>
            <button class="cx-icon-btn" type="button" aria-label="Close" onclick={onclose}>
                <X class="cx-i" aria-hidden="true" />
            </button>
        </div>
        {#if error}
            <ErrorState message={error} {onretry} />
        {:else if trace}
            <dl class="nd-kv">
                <div><dt>Status</dt><dd><StatusIndicator tone={trace.error ? "danger" : "success"} label={trace.status_code ? String(trace.status_code) : trace.error ? "Error" : "OK"} /></dd></div>
                <div><dt>Trace ID</dt><dd><CopyableId id={trace.trace_id} short label="Copy trace ID" /></dd></div>
                <div><dt>Service</dt><dd>{trace.root_service}</dd></div>
                <div><dt>Duration</dt><dd>{formatDuration(trace.duration_ms)}</dd></div>
                <div><dt>Spans</dt><dd>{trace.span_count}</dd></div>
            </dl>
        {/if}
    </div>

    {#if trace}
        <div class="cx-section">
            <div class="cx-section__head"><div><h2>Waterfall</h2></div></div>
            <TraceWaterfall spans={trace.spans} durationMs={trace.duration_ms} selectedId={selectedSpanId} onselect={(span) => (selectedSpanId = span.span_id)} />
        </div>
    {/if}

    {#if selectedSpan}
        <div class="cx-section">
            <div class="cx-section__head">
                <div><h2>{selectedSpan.name}</h2></div>
                {#if selectedSpan.error}<StatusIndicator tone="danger" label="Error" />{/if}
            </div>
            <dl class="nd-kv">
                {#each spanRows(selectedSpan) as [label, value] (label)}
                    <div><dt>{label}</dt><dd class="mono">{value}</dd></div>
                {/each}
            </dl>
        </div>
    {/if}
</aside>
