<script lang="ts">
    import { formatRate } from "$lib/utils/format";
    import { trafficCeiling, trafficPaths, type TrafficPoint } from "$lib/utils/node-detail";

    const GRID_PATH = "M0 1H600M0 70H600M0 139H600";
    const RX_COLOR = "var(--chart-rx)";
    const TX_COLOR = "var(--chart-tx)";

    const SERIES = [
        { key: "rx", color: RX_COLOR, fillOpacity: 0.25 },
        { key: "tx", color: TX_COLOR, fillOpacity: 0.35 },
    ];

    let { points, height = 140, label = "Network traffic" }: { points: TrafficPoint[]; height?: number; label?: string } = $props();

    const latest = $derived(points.length ? points[points.length - 1] : null);
    const ceiling = $derived(trafficCeiling(points));
    const uid = $props.id();
    const paths = $derived(trafficPaths(points, ceiling));
</script>

<div class="db-legend">
    <span><i style="background: {RX_COLOR}"></i>RX {formatRate(latest?.rxBps ?? 0)}</span>
    <span><i style="background: {TX_COLOR}"></i>TX {formatRate(latest?.txBps ?? 0)}</span>
</div>
<div class="db-chart db-chart--wide" style="height: {height}px">
    <div class="db-chart__y" aria-hidden="true">
        <span>{formatRate(ceiling)}</span><span>{formatRate(ceiling / 2)}</span><span>0</span>
    </div>
    <svg viewBox="0 0 600 140" preserveAspectRatio="none" role="img" aria-label={label}>
        <defs>
            {#each SERIES as series (series.key)}
                <linearGradient id="{uid}-{series.key}" x1="0" y1="0" x2="0" y2="1">
                    <stop offset="0" style="stop-color: {series.color}; stop-opacity: {series.fillOpacity}"></stop>
                    <stop offset="1" style="stop-color: {series.color}; stop-opacity: 0"></stop>
                </linearGradient>
            {/each}
        </defs>
        <path class="db-gridline" d={GRID_PATH}></path>
        {#if paths.rx}
            <path d={paths.rxArea} fill="url(#{uid}-rx)"></path>
            <path d={paths.txArea} fill="url(#{uid}-tx)"></path>
            <path class="db-line" d={paths.rx} style="stroke: {RX_COLOR}"></path>
            <path class="db-line" d={paths.tx} style="stroke: {TX_COLOR}"></path>
        {/if}
    </svg>
</div>
