<script lang="ts">
    import { ChevronRight, ServerOff } from "@lucide/svelte";
    import EmptyState from "$lib/components/dashboard/empty-state.svelte";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import type { Node, NodeMetrics } from "$lib/api/nodes";
    import { nodeTone, usageTone } from "$lib/utils/dashboard";
    import { memoryPercent } from "$lib/utils/nodes";

    let { nodes, metrics, loading }: { nodes: Node[]; metrics: NodeMetrics[]; loading: boolean } = $props();

    const metricsById = $derived(new Map(metrics.map((entry) => [entry.agent_id, entry])));

    function label(status: string): string {
        return status.charAt(0).toUpperCase() + status.slice(1).toLowerCase();
    }
</script>

{#snippet usage(percent: number | null)}
    {#if percent === null}
        <span class="cx-num">&mdash;</span>
    {:else}
        <div class="cx-usage {usageTone(percent) ? `cx-usage--${usageTone(percent)}` : ''}">
            <div class="cx-usage__track"><div class="cx-usage__fill" style="width: {percent}%"></div></div>
            <span class="cx-usage__value">{percent.toFixed(0)}%</span>
        </div>
    {/if}
{/snippet}

<section class="cx-section" aria-labelledby="db-servers-title">
    <div class="cx-section__head">
        <div>
            <h2 id="db-servers-title">Servers</h2>
            <p>Hypervisor nodes in this cluster</p>
        </div>
        <a class="cx-btn cx-btn--ghost cx-btn--sm" href="/nodes">View all<ChevronRight class="cx-i cx-chev" aria-hidden="true" /></a>
    </div>
    {#if loading}
        <div class="db-skeleton-list cx-surface" aria-hidden="true">
            {#each { length: 3 } as _, index (index)}<span class="db-skeleton db-skeleton--row"></span>{/each}
        </div>
    {:else if nodes.length === 0}
        <div class="cx-surface"><EmptyState icon={ServerOff} label="No servers registered" /></div>
    {:else}
        <div class="cx-table-frame">
            <table class="cx-table cx-data-table">
                <thead><tr><th>Server</th><th>Status</th><th>Address</th><th>CPU</th><th>Memory</th><th>Role</th></tr></thead>
                <tbody>
                    {#each nodes as node (node.id)}
                        {@const entry = metricsById.get(node.id)}
                        <tr>
                            <td><a class="cx-link" href="/nodes/{node.id}">{node.name}</a></td>
                            <td><StatusIndicator tone={nodeTone(node.status)} label={label(node.status)} /></td>
                            <td class="cx-num">{node.ip_address ?? "—"}</td>
                            <td>{@render usage(entry?.cpu_usage_percent ?? null)}</td>
                            <td>{@render usage(memoryPercent(entry))}</td>
                            <td class="cx-soft">{label(node.role)}</td>
                        </tr>
                    {/each}
                </tbody>
            </table>
        </div>
    {/if}
</section>
