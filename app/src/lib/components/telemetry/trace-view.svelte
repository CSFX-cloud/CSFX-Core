<script lang="ts">
    import { Search, Waypoints } from "@lucide/svelte";
    import type { Snippet } from "svelte";
    import type { Span, TraceDetail } from "$lib/api/telemetry";
    import CopyableId from "$lib/components/design-system/copyable-id.svelte";
    import EmptyState from "$lib/components/design-system/empty-state.svelte";
    import ErrorState from "$lib/components/design-system/error-state.svelte";
    import SummaryStrip, { type SummaryItem } from "$lib/components/design-system/summary-strip.svelte";
    import SideDrawer from "$lib/components/shell/side-drawer.svelte";
    import { formatAge } from "$lib/utils/format";
    import { formatDuration } from "$lib/utils/telemetry";
    import SpanDetail from "./span-detail.svelte";
    import TraceTree from "./trace-tree.svelte";

    type Props = { trace: TraceDetail | null; error: string | null; empty?: string | null; title?: string; subtitle?: string; onretry: () => void; onclose: () => void; toolbar?: Snippet };

    let { trace, error, empty = null, title = "Loading trace", subtitle, onretry, onclose, toolbar }: Props = $props();

    let query = $state("");
    let selected = $state<Span | null>(null);

    const stats = $derived<SummaryItem[]>(
        trace
            ? [
                  { label: "Duration", value: formatDuration(trace.duration_ms), detail: "end to end" },
                  { label: "Spans", value: trace.span_count, detail: "recorded" },
                  { label: "Errors", value: trace.spans.filter((span) => span.error).length, detail: "failed spans" },
                  { label: "Age", value: formatAge(trace.started_at), detail: "ago" },
              ]
            : [],
    );

    $effect(() => {
        trace?.trace_id;
        selected = null;
        query = "";
    });
</script>

<SideDrawer open full title={trace?.root_name ?? title} subtitle={trace?.root_service ?? subtitle} {onclose}>
    <div class="tl-view">
        {#if empty}
            <EmptyState icon={Waypoints} title="No sampled traces" description={empty} />
        {:else if error}
            <ErrorState message={error} {onretry} />
        {:else}
            {#if trace}<SummaryStrip items={stats} label="Trace summary" />{/if}
            <div class="tl-view__bar">
                {#if trace}<CopyableId id={trace.trace_id} label="Copy trace ID" />{/if}
                {@render toolbar?.()}
                <label class="cx-search-field">
                    <Search class="cx-i" aria-hidden="true" />
                    <input type="search" placeholder="Search in trace" aria-label="Search in trace" bind:value={query} />
                </label>
            </div>
            {#if trace}
                <div class="tl-view__body" class:tl-view__body--detail={selected}>
                    <TraceTree spans={trace.spans} durationMs={trace.duration_ms} {query} selectedId={selected?.span_id ?? null} onselect={(span) => (selected = span)} />
                    {#if selected}<SpanDetail span={selected} onclose={() => (selected = null)} />{/if}
                </div>
            {:else}
                <div class="db-skeleton-list" aria-hidden="true">
                    {#each { length: 8 } as _, index (index)}<span class="db-skeleton db-skeleton--row"></span>{/each}
                </div>
            {/if}
        {/if}
    </div>
</SideDrawer>
