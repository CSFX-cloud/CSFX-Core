<script lang="ts">
    import { Search, X } from "@lucide/svelte";
    import type { Snippet } from "svelte";
    import type { Span, TraceDetail } from "$lib/api/telemetry";
    import CopyableId from "$lib/components/design-system/copyable-id.svelte";
    import ErrorState from "$lib/components/design-system/error-state.svelte";
    import { formatAge } from "$lib/utils/format";
    import { formatDuration } from "$lib/utils/telemetry";
    import SpanDetail from "./span-detail.svelte";
    import TraceTree from "./trace-tree.svelte";

    type Props = { trace: TraceDetail | null; error: string | null; onretry: () => void; onclose: () => void; toolbar?: Snippet };

    let { trace, error, onretry, onclose, toolbar }: Props = $props();

    let query = $state("");
    let selected = $state<Span | null>(null);

    const stats = $derived(
        trace
            ? [
                  ["Spans", String(trace.span_count)],
                  ["Errors", String(trace.spans.filter((span) => span.error).length)],
                  ["Age", formatAge(trace.started_at)],
                  ["Duration", formatDuration(trace.duration_ms)],
              ]
            : [],
    );

    $effect(() => {
        trace?.trace_id;
        selected = null;
        query = "";
    });
</script>

<section class="cx-surface tl-view" aria-label="Trace">
    <header class="tl-view__head">
        <div>
            <h2>{trace?.root_name ?? "Loading trace"}</h2>
            <p>{trace?.root_service ?? ""}</p>
        </div>
        <dl class="tl-view__stats">
            {#each stats as [label, value] (label)}
                <div><dt>{label}</dt><dd>{value}</dd></div>
            {/each}
        </dl>
        <button class="cx-icon-btn cx-icon-btn--sm" type="button" aria-label="Close trace" onclick={onclose}>
            <X class="cx-i" aria-hidden="true" />
        </button>
    </header>

    {#if error}
        <ErrorState message={error} {onretry} />
    {:else if !trace}
        <div class="db-skeleton-list" aria-hidden="true">
            {#each { length: 6 } as _, index (index)}<span class="db-skeleton db-skeleton--row"></span>{/each}
        </div>
    {:else}
        <div class="tl-view__bar">
            <CopyableId id={trace.trace_id} label="Copy trace ID" />
            {@render toolbar?.()}
            <label class="cx-search-field">
                <Search class="cx-i" aria-hidden="true" />
                <input type="search" placeholder="Search in trace" aria-label="Search in trace" bind:value={query} />
            </label>
        </div>
        <div class="tl-view__body" class:tl-view__body--detail={selected}>
            <TraceTree spans={trace.spans} durationMs={trace.duration_ms} {query} selectedId={selected?.span_id ?? null} onselect={(span) => (selected = span)} />
            {#if selected}<SpanDetail span={selected} onclose={() => (selected = null)} />{/if}
        </div>
    {/if}
</section>
