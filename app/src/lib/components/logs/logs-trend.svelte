<script lang="ts">
    import type { LogsTrendPoint } from "$lib/api/logs";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import { LEVELS, levelMeta } from "$lib/utils/logs";

    const MIN_BAR_PERCENT = 4;
    const EDGE_FRACTION = 0.12;

    let { points }: { points: LogsTrendPoint[] } = $props();

    let hoverIndex = $state<number | null>(null);

    const peak = $derived(Math.max(1, ...points.map((point) => point.count)));
    const hovered = $derived(hoverIndex !== null ? (points[hoverIndex] ?? null) : null);
    const position = $derived(points.length > 1 && hoverIndex !== null ? hoverIndex / (points.length - 1) : 0);
    const shift = $derived(position < EDGE_FRACTION ? "0%" : position > 1 - EDGE_FRACTION ? "-100%" : "-50%");

    const ACTIVE_COLOR = "var(--chart-cpu)";
    const EMPTY_COLOR = "var(--border-200)";

    function segments(point: LogsTrendPoint): { key: string; color: string; count: number }[] {
        const stacked = LEVELS.map((level) => ({ key: level, color: levelMeta(level).dot, count: point.levels?.[level] ?? 0 })).filter((segment) => segment.count > 0);
        return stacked.length > 0 ? stacked : [{ key: "all", color: point.count > 0 ? ACTIVE_COLOR : EMPTY_COLOR, count: 1 }];
    }

    function track(event: PointerEvent) {
        if (points.length === 0) return;
        const bounds = (event.currentTarget as HTMLElement).getBoundingClientRect();
        const fraction = Math.min(1, Math.max(0, (event.clientX - bounds.left) / bounds.width));
        hoverIndex = Math.min(points.length - 1, Math.floor(fraction * points.length));
    }
</script>

<div class="lg-trend" role="img" aria-label="Log events over the selected time range" onpointermove={track} onpointerleave={() => (hoverIndex = null)}>
    {#each points as point, index (point.start)}
        <span class:active={index === hoverIndex} style="height: {Math.max(MIN_BAR_PERCENT, (point.count / peak) * 100)}%">
            {#each segments(point) as segment (segment.key)}<i style="flex: {segment.count}; background: {segment.color}"></i>{/each}
        </span>
    {/each}
    {#if hovered}
        <div class="lg-trend__tip" style="left: {position * 100}%; transform: translateX({shift})">
            <b>{hovered.count.toLocaleString()}</b>
            {#each LEVELS.filter((level) => hovered?.levels?.[level]) as level (level)}
                <span class="lg-trend__level"><StatusIndicator tone={levelMeta(level).tone} label={levelMeta(level).label} /><b>{hovered.levels?.[level]}</b></span>
            {/each}
            <span>{new Date(hovered.start).toLocaleString()}</span>
        </div>
    {/if}
</div>
