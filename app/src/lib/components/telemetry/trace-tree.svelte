<script lang="ts">
    import { SvelteSet } from "svelte/reactivity";
    import { ChevronDown, ChevronUp } from "@lucide/svelte";
    import type { Span } from "$lib/api/telemetry";
    import { formatDuration, serviceColor, spanOperation, spanTree, TIMELINE_TICKS } from "$lib/utils/telemetry";

    const PERCENT = 100;
    const MIN_BAR_PERCENT = 0.4;
    const LABEL_FLIP_FRACTION = 0.6;

    type Props = { spans: Span[]; durationMs: number; query: string; selectedId: string | null; onselect: (span: Span) => void };

    let { spans, durationMs, query, selectedId, onselect }: Props = $props();

    const collapsed = new SvelteSet<string>();
    const nodes = $derived(spanTree(spans, collapsed));
    const services = $derived([...new Set(spans.map((span) => span.service))]);
    const scale = $derived(Math.max(1, durationMs));
    const needle = $derived(query.trim().toLowerCase());

    const matches = (span: Span) => !needle || [span.name, span.service, spanOperation(span)].some((text) => text.toLowerCase().includes(needle));
    const startFraction = (span: Span) => span.offset_ms / scale;
    const widthPercent = (span: Span) => Math.max(MIN_BAR_PERCENT, (span.duration_ms / scale) * PERCENT);

    function toggle(spanId: string) {
        if (collapsed.has(spanId)) collapsed.delete(spanId);
        else collapsed.add(spanId);
    }
</script>

<div class="tl-tree" role="tree" aria-label="Span tree">
    <div class="tl-tree__head" aria-hidden="true">
        <span>Span</span>
        <span class="tl-ticks">
            {#each TIMELINE_TICKS as tick (tick)}
                <span style="left: {tick * PERCENT}%">{formatDuration(durationMs * tick)}</span>
            {/each}
        </span>
    </div>
    {#each nodes as node (node.span.span_id)}
        {@const span = node.span}
        {@const left = startFraction(span)}
        <div class="tl-row" class:tl-row--dim={!matches(span)} role="treeitem" aria-selected={selectedId === span.span_id} aria-expanded={node.childCount ? !collapsed.has(span.span_id) : undefined}>
            <button class="tl-row__hit" type="button" aria-label="Show span {span.name}" onclick={() => onselect(span)}></button>
            <div class="tl-row__tree">
                {#each node.guides.slice(1) as line, index (index)}<span class="tl-guide" class:tl-guide--line={line}></span>{/each}
                {#if node.depth > 0}<span class="tl-guide {node.last ? 'tl-guide--elbow' : 'tl-guide--tee'}"></span>{/if}
                {#if node.childCount}
                    <button class="tl-toggle" type="button" aria-label="{collapsed.has(span.span_id) ? 'Expand' : 'Collapse'} {span.name}" onclick={() => toggle(span.span_id)}>
                        {node.childCount}
                        {#if collapsed.has(span.span_id)}<ChevronDown aria-hidden="true" />{:else}<ChevronUp aria-hidden="true" />{/if}
                    </button>
                {/if}
                <span class="tl-dot" class:tl-dot--error={span.error} style="background: {serviceColor(span.service, services)}"></span>
                <span class="tl-row__label" title="{spanOperation(span)} - {span.name}"><b>{spanOperation(span)}</b> - {span.name}</span>
            </div>
            <div class="tl-row__time">
                <span class="tl-bar" class:tl-bar--error={span.error} style="left: {left * PERCENT}%; width: {widthPercent(span)}%; background: {serviceColor(span.service, services)}"></span>
                {#if left > LABEL_FLIP_FRACTION}
                    <span class="tl-bar__label" style="right: {(1 - left) * PERCENT}%">{formatDuration(span.duration_ms)}</span>
                {:else}
                    <span class="tl-bar__label" style="left: {left * PERCENT + widthPercent(span)}%">{formatDuration(span.duration_ms)}</span>
                {/if}
            </div>
        </div>
    {/each}
</div>
