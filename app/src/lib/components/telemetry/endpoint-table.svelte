<script lang="ts">
    import { Gauge } from "@lucide/svelte";
    import type { EndpointLatency } from "$lib/api/telemetry";
    import EmptyState from "$lib/components/design-system/empty-state.svelte";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import { formatPercent } from "$lib/utils/format";
    import { endpointKey, errorRate, formatDuration, latencyTone } from "$lib/utils/telemetry";

    const SKELETON_ROWS = 6;
    const PERCENT = 100;
    const ERROR_RATE_WARNING = 0.01;

    type Props = { endpoints: EndpointLatency[]; groupId: string; loading: boolean; selectedKey: string | null; onselect: (endpoint: EndpointLatency) => void };

    let { endpoints, groupId, loading, selectedKey, onselect }: Props = $props();

    const sorted = $derived([...endpoints].sort((a, b) => b.p95_ms - a.p95_ms));
    const tracesHref = (endpoint: EndpointLatency) => {
        const params = new URLSearchParams({ service: endpoint.service, q: endpoint.route });
        if (groupId) params.set("resource_group_id", groupId);
        return `/tracing?${params}`;
    };
</script>

{#if loading}
    <div class="db-skeleton-list" aria-hidden="true">
        {#each { length: SKELETON_ROWS } as _, index (index)}<span class="db-skeleton db-skeleton--row"></span>{/each}
    </div>
{:else if sorted.length === 0}
    <EmptyState icon={Gauge} title="No requests recorded" description="Nothing matches the current filters." />
{:else}
    <div class="cx-table-frame">
        <table class="cx-table cx-data-table cx-data-table--dense" aria-label="Endpoint latency">
            <thead>
                <tr><th>Endpoint</th><th>Service</th><th>Requests</th><th>Error rate</th><th>p50</th><th>p95</th><th>p99</th><th></th></tr>
            </thead>
            <tbody>
                {#each sorted as endpoint (endpointKey(endpoint))}
                    {@const rate = errorRate(endpoint.errors, endpoint.requests)}
                    {@const tone = latencyTone(endpoint.p95_ms)}
                    <tr aria-selected={selectedKey === endpointKey(endpoint)}>
                        <td class="db-cell-fill tl-route" title="{endpoint.method} {endpoint.route}">
                            <button class="cx-link" type="button" onclick={() => onselect(endpoint)}><span class="cx-soft">{endpoint.method}</span> {endpoint.route}</button>
                        </td>
                        <td class="cx-soft db-cell-fit">{endpoint.service}</td>
                        <td class="cx-num db-cell-fit">{endpoint.requests.toLocaleString()}</td>
                        <td class="cx-num db-cell-fit">
                            {#if rate >= ERROR_RATE_WARNING}<StatusIndicator tone="danger" label={formatPercent(rate * PERCENT)} />{:else}{formatPercent(rate * PERCENT)}{/if}
                        </td>
                        <td class="cx-num db-cell-fit">{formatDuration(endpoint.p50_ms)}</td>
                        <td class="cx-num db-cell-fit">{#if tone}<StatusIndicator {tone} label={formatDuration(endpoint.p95_ms)} />{:else}{formatDuration(endpoint.p95_ms)}{/if}</td>
                        <td class="cx-num db-cell-fit">{formatDuration(endpoint.p99_ms)}</td>
                        <td class="db-cell-fit"><a class="cx-link" href={tracesHref(endpoint)}>All traces</a></td>
                    </tr>
                {/each}
            </tbody>
        </table>
    </div>
{/if}
