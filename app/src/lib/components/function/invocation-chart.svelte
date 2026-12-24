<script lang="ts">
    import type { FunctionMetricsPoint } from "$lib/api/functions";
    import { formatBucket } from "$lib/utils/dashboard";
    import { formatMilliseconds } from "$lib/utils/functions";

    const TOOLTIP_FLIP_FRACTION = 0.6;
    const PERCENT = 100;

    let { points, wideRange }: { points: FunctionMetricsPoint[]; wideRange: boolean } = $props();

    let hoverIndex = $state<number | null>(null);

    const ceiling = $derived(Math.max(1, ...points.map((point) => point.invocations)));
    const hovered = $derived(hoverIndex !== null ? (points[hoverIndex] ?? null) : null);
    const left = $derived(hoverIndex === null ? 0 : ((hoverIndex + 0.5) / points.length) * PERCENT);
</script>

<div class="db-legend">
    <span><i class="fn-ok"></i>Successful</span>
    <span><i class="fn-failed"></i>Failed</span>
</div>
<div class="db-chart db-chart--wide">
    <div class="db-chart__y" aria-hidden="true"><span>{ceiling.toLocaleString()}</span><span>0</span></div>
    <div class="db-chart__plot" role="presentation" onpointerleave={() => (hoverIndex = null)}>
        <div class="fn-bars" role="img" aria-label="Invocations over time, successful and failed">
            {#each points as point, index (point.start)}
                <div class="fn-bar" role="presentation" onpointerenter={() => (hoverIndex = index)}>
                    <span class="fn-failed" style="height: {(point.errors / ceiling) * PERCENT}%"></span>
                    <span class="fn-ok" style="height: {((point.invocations - point.errors) / ceiling) * PERCENT}%"></span>
                </div>
            {/each}
        </div>
        {#if hovered}
            <div class="db-tooltip" style="left: {left}%; transform: translateX({left / PERCENT > TOOLTIP_FLIP_FRACTION ? 'calc(-100% - 12px)' : '12px'})">
                <time datetime={hovered.start}>{formatBucket(hovered.start, wideRange ? "7d" : "24h")}</time>
                <span class="db-tooltip__row"><span>Invocations</span><b>{hovered.invocations.toLocaleString()}</b></span>
                <span class="db-tooltip__row"><span>Failed</span><b>{hovered.errors.toLocaleString()}</b></span>
                <span class="db-tooltip__row"><span>Average duration</span><b>{formatMilliseconds(hovered.average_ms)}</b></span>
            </div>
        {/if}
    </div>
</div>

<style>
    .fn-bars {
        display: flex;
        align-items: stretch;
        gap: 2px;
        height: 100%;
    }
    .fn-bar {
        display: flex;
        flex: 1;
        flex-direction: column;
        justify-content: flex-end;
        gap: 1px;
    }
    .fn-bar:hover {
        background: var(--bg-300);
    }
    .fn-bar span {
        border-radius: 2px 2px 0 0;
    }
    .fn-ok {
        background: var(--success);
    }
    .fn-failed {
        background: var(--danger);
    }
</style>
