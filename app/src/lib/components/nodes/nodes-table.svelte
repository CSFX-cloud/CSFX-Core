<script lang="ts">
    import { saveBlob } from "$lib/utils/download";
    import { ArrowUpDown, Download, RefreshCw, Search, Server } from "@lucide/svelte";
    import type { Node, NodeMetrics } from "$lib/api/nodes";
    import FilterSelect, { statusOptions } from "$lib/components/design-system/filter-select.svelte";
    import CopyableId from "$lib/components/design-system/copyable-id.svelte";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import { usageTone } from "$lib/utils/dashboard";
    import {
        diskPercent,
        formatHeartbeat,
        isInMaintenance,
        maintenanceLabel,
        matchesQuery,
        matchesStatus,
        memoryPercent,
        nodesCsv,
        sortValue,
        type SortColumn,
    } from "$lib/utils/nodes";
    import { statusLabel } from "$lib/utils/tone";

    type Props = { nodes: Node[]; metrics: NodeMetrics[]; refreshing: boolean; onRefresh: () => void };

    const USAGE_COLUMNS: { column: SortColumn; label: string }[] = [
        { column: "cpu", label: "CPU" },
        { column: "memory", label: "Memory" },
        { column: "disk", label: "Disk" },
    ];

    let { nodes, metrics, refreshing, onRefresh }: Props = $props();

    let query = $state("");
    let status = $state("");
    let dense = $state(false);
    let sortColumn = $state<SortColumn>("hostname");
    let sortAscending = $state(true);

    const metricsById = $derived(new Map(metrics.map((entry) => [entry.agent_id, entry])));
    const statuses = $derived(statusOptions(nodes.map((node) => node.status.toLowerCase())));
    const visible = $derived(nodes.filter((node) => matchesStatus(node, status) && matchesQuery(node, query)).sort(compare));

    function compare(a: Node, b: Node): number {
        const left = sortValue(a, metricsById.get(a.id), sortColumn);
        const right = sortValue(b, metricsById.get(b.id), sortColumn);
        if (left === right) return 0;
        return (left < right ? -1 : 1) * (sortAscending ? 1 : -1);
    }

    function toggleSort(column: SortColumn) {
        sortAscending = sortColumn === column ? !sortAscending : true;
        sortColumn = column;
    }

    function exportCsv() {
        saveBlob(new Blob([nodesCsv(visible, metricsById)], { type: "text/csv;charset=utf-8;" }), `nodes-${new Date().toISOString().slice(0, 10)}.csv`);
    }
</script>

{#snippet sortHeader(column: SortColumn, text: string)}
    <th aria-sort={sortColumn === column ? (sortAscending ? "ascending" : "descending") : "none"}>
        <button class="nl-sort" type="button" onclick={() => toggleSort(column)}>
            {text}
            <ArrowUpDown class="cx-i" aria-hidden="true" style={sortColumn === column ? "color: var(--ink)" : ""} />
        </button>
    </th>
{/snippet}

{#snippet usage(percent: number | null)}
    {#if percent === null}
        <span class="cx-soft">&mdash;</span>
    {:else}
        <div class="cx-usage {usageTone(percent) ? `cx-usage--${usageTone(percent)}` : ''}">
            <div class="cx-usage__track"><div class="cx-usage__fill" style="width: {percent}%"></div></div>
            <span class="cx-usage__value">{percent.toFixed(0)}%</span>
        </div>
    {/if}
{/snippet}

<section class="rg-list" aria-label="All nodes">
    <div class="cx-toolbar">
        <label class="cx-search-field">
            <Search class="cx-i" aria-hidden="true" />
            <input type="search" placeholder="Filter by name or IP" aria-label="Filter nodes" bind:value={query} />
        </label>
        <FilterSelect label="Status" bind:value={status} options={statuses} />
        <div class="cx-segmented" role="group" aria-label="Row density">
            <button type="button" aria-pressed={!dense} onclick={() => (dense = false)}>Comfortable</button>
            <button type="button" aria-pressed={dense} onclick={() => (dense = true)}>Compact</button>
        </div>
        <button class="cx-icon-btn cx-toolbar__icon" type="button" aria-label="Export as CSV" title="Export as CSV" disabled={visible.length === 0} onclick={exportCsv}>
            <Download class="cx-i" aria-hidden="true" />
        </button>
        <button class="cx-icon-btn cx-toolbar__icon" type="button" aria-label="Refresh" disabled={refreshing} aria-busy={refreshing} onclick={onRefresh}>
            <RefreshCw class="cx-i {refreshing ? 'db-spin' : ''}" aria-hidden="true" />
        </button>
    </div>
    <div class="cx-table-frame">
        <table class="cx-table cx-data-table" class:cx-data-table--dense={dense}>
            <thead>
                <tr>
                    {@render sortHeader("hostname", "Name")}
                    {@render sortHeader("status", "Status")}
                    <th>ID</th>
                    <th>IP address</th>
                    {#each USAGE_COLUMNS as entry (entry.column)}{@render sortHeader(entry.column, entry.label)}{/each}
                    <th>Last heartbeat (UTC)</th>
                </tr>
            </thead>
            <tbody>
                {#each visible as node (node.id)}
                    {@const entry = metricsById.get(node.id)}
                    <tr>
                        <td>
                            <div class="rs-name">
                                <Server class="cx-i" aria-hidden="true" />
                                <span class="rs-text">
                                    <a class="rs-link" href="/nodes/{node.id}">{node.name}</a>
                                    <span>{statusLabel(node.role)} &middot; {node.architecture}</span>
                                </span>
                            </div>
                        </td>
                        <td>
                            {#if isInMaintenance(node)}
                                <StatusIndicator tone="warning" label="Maintenance" title={maintenanceLabel(node.maintenance_until ?? "")} />
                            {:else if node.cordoned}
                                <StatusIndicator tone="warning" label="Cordoned" />
                            {:else}
                                <StatusIndicator status={node.status} />
                            {/if}
                        </td>
                        <td><CopyableId id={node.id} short /></td>
                        <td class="cx-num">{node.ip_address ?? "—"}</td>
                        <td>{@render usage(entry?.cpu_usage_percent ?? null)}</td>
                        <td>{@render usage(memoryPercent(entry))}</td>
                        <td>{@render usage(diskPercent(entry))}</td>
                        <td class="cx-num">{formatHeartbeat(node.last_heartbeat)}</td>
                    </tr>
                {:else}
                    <tr><td class="cx-soft" colspan="8">No nodes match the current filters.</td></tr>
                {/each}
            </tbody>
        </table>
    </div>
</section>
