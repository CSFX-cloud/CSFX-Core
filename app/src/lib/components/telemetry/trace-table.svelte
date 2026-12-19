<script lang="ts">
    import { Waypoints } from "@lucide/svelte";
    import type { TraceSummary } from "$lib/api/telemetry";
    import EmptyState from "$lib/components/design-system/empty-state.svelte";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import TablePager from "$lib/components/design-system/table-pager.svelte";
    import { formatDuration, latencyTone } from "$lib/utils/telemetry";

    const SKELETON_ROWS = 8;
    const PERCENT = 100;

    type Props = {
        traces: TraceSummary[];
        selectedId: string | null;
        loading: boolean;
        offset: number;
        total: number;
        pageSize: number;
        onselect: (trace: TraceSummary) => void;
        onpage: (offset: number) => void;
        onsize: (size: number) => void;
    };

    let { traces, selectedId, loading, offset, total, pageSize, onselect, onpage, onsize }: Props = $props();

    const compact = $derived(selectedId !== null);
    const longest = $derived(Math.max(1, ...traces.map((trace) => trace.duration_ms)));
    const time = (value: string) => value.slice(0, 19).replace("T", " ");
    const statusLabel = (trace: TraceSummary) => (trace.status_code ? String(trace.status_code) : trace.error ? "Error" : "OK");
</script>

{#if loading}
    <div class="db-skeleton-list" aria-hidden="true">
        {#each { length: SKELETON_ROWS } as _, index (index)}<span class="db-skeleton db-skeleton--row"></span>{/each}
    </div>
{:else if traces.length === 0}
    <EmptyState icon={Waypoints} title="No traces" description="Nothing matches the current filters." />
{:else}
    <div class="cx-table-frame">
        <table class="cx-table cx-data-table cx-data-table--dense" aria-label="Traces">
            <thead>
                <tr><th>Status</th><th>Trace</th>{#if !compact}<th>Service</th><th>Spans</th>{/if}<th>Duration</th>{#if !compact}<th>Started</th>{/if}</tr>
            </thead>
            <tbody>
                {#each traces as trace (trace.trace_id)}
                    <tr aria-selected={selectedId === trace.trace_id}>
                        <td class="db-cell-fit"><StatusIndicator tone={trace.error ? "danger" : "success"} label={statusLabel(trace)} /></td>
                        <td class="db-cell-fill tl-route" title={trace.root_name}>
                            <button class="cx-link" type="button" onclick={() => onselect(trace)}>{trace.root_name}</button>
                        </td>
                        {#if !compact}
                            <td class="cx-soft db-cell-fit">{trace.root_service}</td>
                            <td class="cx-num db-cell-fit">{trace.span_count}</td>
                        {/if}
                        <td class="cx-num db-cell-fit">
                            <span class="tl-duration">
                                {formatDuration(trace.duration_ms)}
                                <span class="tl-duration__track"><span class="tl-duration__bar" data-tone={latencyTone(trace.duration_ms)} style="width: {(trace.duration_ms / longest) * PERCENT}%"></span></span>
                            </span>
                        </td>
                        {#if !compact}<td class="cx-num db-cell-fit">{time(trace.started_at)}</td>{/if}
                    </tr>
                {/each}
            </tbody>
        </table>
    </div>
    <TablePager {offset} {total} {pageSize} noun="traces" {onpage} {onsize} />
{/if}
