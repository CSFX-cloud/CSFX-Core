<script lang="ts" generics="K extends string">
    import type { ComponentProps } from "svelte";
    import LineChart from "$lib/components/dashboard/line-chart.svelte";

    type Chart = ComponentProps<typeof LineChart<K>>;
    type Props = Pick<Chart, "points" | "series" | "yMax" | "format"> & { title: string; description: string };

    let { title, description, points, series, yMax, format }: Props = $props();

    const latest = $derived(points.at(-1));
</script>

<section class="cx-surface dbs-chart" aria-label={title}>
    <h2>{title}</h2>
    <p class="cx-hint">{description}</p>
    {#if points.length < 2 || !latest}
        <p class="cx-hint dbs-chart__wait">Collecting samples.</p>
    {:else}
        <div class="db-legend">
            {#each series as item (item.key)}<span><i style="background: {item.color}"></i>{item.label} {format(latest[item.key])}</span>{/each}
        </div>
        <LineChart {points} {series} range="1h" {yMax} {format} label={title} />
    {/if}
</section>
