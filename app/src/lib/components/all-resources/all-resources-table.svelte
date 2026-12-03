<script lang="ts">
    import { RefreshCw, Search, Square } from "@lucide/svelte";
    import { restartWorkload, stopWorkload, type ResourceGroup } from "$lib/api/resource-groups";
    import BulkBar from "$lib/components/design-system/bulk-bar.svelte";
    import FilterSelect, { ATTENTION_OPTION, statusOptions } from "$lib/components/design-system/filter-select.svelte";
    import SelectionCell from "$lib/components/design-system/selection-cell.svelte";
    import RgIcon from "$lib/components/rg-icon.svelte";
    import { filterRows, isWorkloadRow, rowKey } from "$lib/utils/all-resources";
    import type { OverviewRow } from "$lib/utils/global-resources";
    import OverviewRowView from "./overview-row.svelte";

    type Props = {
        rows: OverviewRow[];
        groups: Map<string, ResourceGroup>;
        owners: Map<string, string>;
        refreshing: boolean;
        onRefresh: () => Promise<void>;
        onError: (message: string) => void;
        status?: string;
        label?: string;
    };

    let { rows, groups, owners, refreshing, onRefresh, onError, status = $bindable(""), label = "All resources" }: Props = $props();

    let query = $state("");
    let kind = $state("");
    let groupId = $state("");
    let dense = $state(false);
    let selection = $state<Set<string>>(new Set());

    const kindOptions = $derived([...new Map(rows.map((row) => [row.kind, { value: row.kind, label: row.kind, service: row.service }])).values()]);
    const statuses = $derived([ATTENTION_OPTION, ...statusOptions(rows.flatMap((row) => (row.status ? [row.status] : [])))]);
    const groupOptions = $derived([...groups.values()].filter((group) => rows.some((row) => row.groupId === group.id)).map((group) => ({ value: group.id, label: group.name })));
    const visible = $derived(filterRows(rows, { query, kind, status, groupId }));
    const selectedRows = $derived(visible.filter((row) => selection.has(rowKey(row))));
    const workloadTargets = $derived(selectedRows.filter(isWorkloadRow));
    const allState = $derived<boolean | "mixed">(selectedRows.length === 0 ? false : selectedRows.length === visible.length ? true : "mixed");

    function toggleRow(row: OverviewRow) {
        const next = new Set(selection);
        if (!next.delete(rowKey(row))) next.add(rowKey(row));
        selection = next;
    }

    function toggleAll() {
        selection = allState === true ? new Set() : new Set(visible.map(rowKey));
    }

    async function run(action: (id: string) => Promise<unknown>, targets: OverviewRow[], failure: string) {
        try {
            await Promise.all(targets.map((row) => action(row.id)));
            await onRefresh();
        } catch (e) {
            onError(e instanceof Error ? e.message : failure);
        }
    }

    async function bulk(action: (id: string) => Promise<unknown>, failure: string) {
        await run(action, workloadTargets, failure);
        selection = new Set();
    }
</script>

{#snippet groupIcon(id: string)}
    {@const group = groups.get(id)}
    {#if group}<RgIcon id={group.id} icon={group.icon} color={group.color} hasIconImage={group.has_icon_image} size={16} />{/if}
{/snippet}

<section class="rg-list" aria-label={label}>
    <div class="cx-toolbar">
        <label class="cx-search-field">
            <Search class="cx-i" aria-hidden="true" />
            <input type="search" placeholder="Filter by name" aria-label="Filter by name" bind:value={query} />
        </label>
        {#if kindOptions.length > 1}<FilterSelect label="Type" bind:value={kind} options={kindOptions} />{/if}
        <FilterSelect label="Status" bind:value={status} options={statuses} />
        <FilterSelect label="Resource group" bind:value={groupId} options={groupOptions} optionIcon={groupIcon} />
        <div class="cx-segmented" role="group" aria-label="Row density">
            <button type="button" aria-pressed={!dense} onclick={() => (dense = false)}>Comfortable</button>
            <button type="button" aria-pressed={dense} onclick={() => (dense = true)}>Compact</button>
        </div>
        <button class="cx-icon-btn cx-toolbar__icon" type="button" aria-label="Refresh" disabled={refreshing} aria-busy={refreshing} onclick={onRefresh}>
            <RefreshCw class="cx-i {refreshing ? 'db-spin' : ''}" aria-hidden="true" />
        </button>
    </div>
    {#if selectedRows.length > 0}
        <BulkBar count={selectedRows.length} onclear={() => (selection = new Set())}>
            <button class="cx-btn cx-btn--secondary cx-btn--sm" type="button" disabled={workloadTargets.length === 0} onclick={() => bulk(restartWorkload, "Failed to restart resources")}>
                <RefreshCw class="cx-i" aria-hidden="true" />Restart
            </button>
            <button class="cx-btn cx-btn--secondary cx-btn--sm" type="button" disabled={workloadTargets.length === 0} onclick={() => bulk(stopWorkload, "Failed to stop resources")}>
                <Square class="cx-i" aria-hidden="true" />Stop
            </button>
        </BulkBar>
    {/if}
    <div class="cx-table-frame">
        <table class="cx-table cx-data-table" class:cx-data-table--dense={dense}>
            <thead><tr><SelectionCell header checked={allState} label="Select all" ontoggle={toggleAll} /><th>Name</th><th>Status</th><th>ID</th><th>Details</th><th>Resource group</th><th>Owner</th><th>Created (UTC)</th><th><span class="db-sr-only">Actions</span></th></tr></thead>
            <tbody>
                {#each visible as row (rowKey(row))}
                    <OverviewRowView
                        {row}
                        group={row.groupId ? groups.get(row.groupId) : undefined}
                        owner={owners.get(row.id)}
                        selected={selection.has(rowKey(row))}
                        onSelect={() => toggleRow(row)}
                        onRestart={isWorkloadRow(row) ? () => run(restartWorkload, [row], "Failed to restart resource") : undefined}
                        onStop={isWorkloadRow(row) ? () => run(stopWorkload, [row], "Failed to stop resource") : undefined}
                    />
                {:else}
                    <tr><td></td><td class="cx-soft" colspan="8">No resources match the current filters.</td></tr>
                {/each}
            </tbody>
        </table>
    </div>
</section>
