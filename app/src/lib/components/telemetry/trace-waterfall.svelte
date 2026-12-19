<script lang="ts">
    import type { Span } from "$lib/api/telemetry";
    import { formatDuration, serviceColor, spanRows } from "$lib/utils/telemetry";

    const PERCENT = 100;
    const MIN_BAR_PERCENT = 0.6;
    const INDENT_PX = 12;

    type Props = { spans: Span[]; durationMs: number; selectedId: string | null; onselect: (span: Span) => void };

    let { spans, durationMs, selectedId, onselect }: Props = $props();

    const rows = $derived(spanRows(spans));
    const services = $derived([...new Set(rows.map((row) => row.span.service))]);
    const scale = $derived(Math.max(1, durationMs));
</script>

<div class="db-legend">
    {#each services as service (service)}
        <span><i style="background: {serviceColor(service, services)}"></i>{service}</span>
    {/each}
</div>
<ol class="tl-waterfall" aria-label="Spans">
    {#each rows as { span, depth } (span.span_id)}
        <li>
            <button type="button" class="tl-span" aria-pressed={selectedId === span.span_id} onclick={() => onselect(span)}>
                <span class="tl-span__name" style="padding-left: {depth * INDENT_PX}px" title="{span.service}: {span.name}">
                    {span.name}
                </span>
                <span class="tl-span__track">
                    <span
                        class="tl-span__bar"
                        class:tl-span__bar--error={span.error}
                        style="left: {(span.offset_ms / scale) * PERCENT}%; width: {Math.max(MIN_BAR_PERCENT, (span.duration_ms / scale) * PERCENT)}%; background: {serviceColor(span.service, services)}"
                    ></span>
                </span>
                <span class="tl-span__time">{formatDuration(span.duration_ms)}</span>
            </button>
        </li>
    {/each}
</ol>
