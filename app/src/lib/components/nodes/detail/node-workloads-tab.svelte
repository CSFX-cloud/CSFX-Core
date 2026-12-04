<script lang="ts">
    import { Box, ChevronRight } from "@lucide/svelte";
    import type { Workload } from "$lib/api/resource-groups";
    import EmptyState from "$lib/components/design-system/empty-state.svelte";
    import ErrorState from "$lib/components/design-system/error-state.svelte";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import SummaryStrip from "$lib/components/design-system/summary-strip.svelte";
    import ServiceIcon from "$lib/components/shell/service-icon.svelte";
    import { usageTone } from "$lib/utils/dashboard";
    import { formatBytes } from "$lib/utils/format";
    import { knownWorkloadIcon } from "$lib/utils/image-icon";
    import { inventoryUsageItems } from "$lib/utils/inventory-summary";
    import { workloadDetails, workloadHref } from "$lib/utils/resource-items";

    const SUMMARY_ITEMS = 3;

    type Props = { hostname: string; workloads: Workload[]; loading: boolean; error: string | null };

    let { hostname, workloads, loading, error }: Props = $props();

    const summary = $derived(inventoryUsageItems({ workloads, volumes: [], buckets: [] }).slice(0, SUMMARY_ITEMS));

    const href = (workload: Workload) => (workload.resource_group_id ? workloadHref(`/resource-groups/${workload.resource_group_id}`, workload, []) : null);
</script>

{#if error}
    <ErrorState title="Could not load workloads" message={error} />
{:else if loading}
    <div class="db-skeleton sv-skeleton" aria-hidden="true"></div>
{:else if workloads.length === 0}
    <EmptyState icon={Box} title="No workloads on this node" description="VMs and containers the orchestrator places on {hostname} appear here.">
        <a class="cx-btn cx-btn--secondary cx-btn--sm" href="/resource-groups">Open resource groups<ChevronRight class="cx-i cx-chev" aria-hidden="true" /></a>
    </EmptyState>
{:else}
    <div class="cx-sections">
        <SummaryStrip items={summary} label="Workloads on {hostname}" />
        <section class="cx-section" aria-labelledby="nd-workloads">
            <div class="cx-section__head"><div><h2 id="nd-workloads">Workloads</h2><p>{workloads.length} scheduled on {hostname}</p></div></div>
            <div class="cx-table-frame">
                <table class="cx-table cx-data-table">
                    <thead><tr><th>Name</th><th>Status</th><th>Image</th><th>Resources</th><th>CPU</th><th>Memory</th></tr></thead>
                    <tbody>
                        {#each workloads as workload (workload.id)}
                            {@const link = href(workload)}
                            <tr>
                                <td>
                                    <div class="rs-name">
                                        <ServiceIcon plain name={workload.runtime_class === "vm" ? "virtual-machines" : "docker-containers"} brand={knownWorkloadIcon(workload.image, workload.runtime_class)} />
                                        <span class="rs-text">
                                            {#if link}<a class="rs-link" href={link}>{workload.service_name ?? workload.name}</a>{:else}<b>{workload.service_name ?? workload.name}</b>{/if}
                                            <span>{workload.runtime_class === "vm" ? "Virtual machine" : "Container"}</span>
                                        </span>
                                    </div>
                                </td>
                                <td><StatusIndicator status={workload.status} /></td>
                                <td class="cx-num">{workload.image}</td>
                                <td class="cx-soft">{workloadDetails(workload)}</td>
                                <td>
                                    {#if workload.cpu_usage_percent == null}
                                        <span class="cx-soft">&mdash;</span>
                                    {:else}
                                        <div class="cx-usage {usageTone(workload.cpu_usage_percent) ? `cx-usage--${usageTone(workload.cpu_usage_percent)}` : ''}">
                                            <div class="cx-usage__track"><div class="cx-usage__fill" style="width: {workload.cpu_usage_percent}%"></div></div>
                                            <span class="cx-usage__value">{workload.cpu_usage_percent.toFixed(0)}%</span>
                                        </div>
                                    {/if}
                                </td>
                                <td class="cx-num">{workload.memory_usage_bytes == null ? "—" : formatBytes(workload.memory_usage_bytes)}</td>
                            </tr>
                        {/each}
                    </tbody>
                </table>
            </div>
        </section>
    </div>
{/if}
