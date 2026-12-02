<script lang="ts">
    import { Pin, PinOff, RefreshCw, Search, Star, StarOff } from "@lucide/svelte";
    import type { ResourceGroup } from "$lib/api/resource-groups";
    import BulkBar from "$lib/components/design-system/bulk-bar.svelte";
    import FilterSelect from "$lib/components/design-system/filter-select.svelte";
    import SelectionCell from "$lib/components/design-system/selection-cell.svelte";
    import { HEALTH_OPTIONS, visibleGroupRows, type GroupListRow } from "$lib/utils/group-list";
    import GroupListRowView from "./group-list-row.svelte";

    const PINNED_OPTIONS = [
        { value: "true", label: "Pinned", icon: Pin },
        { value: "false", label: "Not pinned", icon: PinOff },
    ];

    type Props = {
        rows: GroupListRow[];
        owners: Map<string, string>;
        refreshing: boolean;
        onRefresh: () => Promise<void>;
        onPin: (groups: ResourceGroup[], pinned: boolean) => Promise<void>;
        onDelete: (group: ResourceGroup) => void;
        health?: string;
    };

    let { rows, owners, refreshing, onRefresh, onPin, onDelete, health = $bindable("") }: Props = $props();

    let query = $state("");
    let pinned = $state("");
    let dense = $state(false);
    let selection = $state<Set<string>>(new Set());

    const visible = $derived(visibleGroupRows(rows, { query, health, pinned }));
    const selectedGroups = $derived(visible.filter((row) => selection.has(row.group.id)).map((row) => row.group));
    const allState = $derived<boolean | "mixed">(selectedGroups.length === 0 ? false : selectedGroups.length === visible.length ? true : "mixed");

    function toggleRow(id: string) {
        const next = new Set(selection);
        if (!next.delete(id)) next.add(id);
        selection = next;
    }

    function toggleAll() {
        selection = allState === true ? new Set() : new Set(visible.map((row) => row.group.id));
    }

    async function bulkPin(value: boolean) {
        await onPin(selectedGroups.filter((group) => group.pinned !== value), value);
        selection = new Set();
    }
</script>

<section class="rg-list" aria-label="All resource groups">
    <div class="cx-toolbar">
        <label class="cx-search-field">
            <Search class="cx-i" aria-hidden="true" />
            <input type="search" placeholder="Filter by name" aria-label="Filter by name" bind:value={query} />
        </label>
        <FilterSelect label="Health" bind:value={health} options={HEALTH_OPTIONS} />
        <FilterSelect label="Pinned" bind:value={pinned} options={PINNED_OPTIONS} />
        <div class="cx-segmented" role="group" aria-label="Row density">
            <button type="button" aria-pressed={!dense} onclick={() => (dense = false)}>Comfortable</button>
            <button type="button" aria-pressed={dense} onclick={() => (dense = true)}>Compact</button>
        </div>
        <button class="cx-icon-btn cx-toolbar__icon" type="button" aria-label="Refresh" disabled={refreshing} aria-busy={refreshing} onclick={onRefresh}>
            <RefreshCw class="cx-i {refreshing ? 'db-spin' : ''}" aria-hidden="true" />
        </button>
    </div>
    {#if selectedGroups.length > 0}
        <BulkBar count={selectedGroups.length} onclear={() => (selection = new Set())}>
            <button class="cx-btn cx-btn--secondary cx-btn--sm" type="button" disabled={selectedGroups.every((group) => group.pinned)} onclick={() => bulkPin(true)}>
                <Star class="cx-i" aria-hidden="true" />Add to favorites
            </button>
            <button class="cx-btn cx-btn--secondary cx-btn--sm" type="button" disabled={!selectedGroups.some((group) => group.pinned)} onclick={() => bulkPin(false)}>
                <StarOff class="cx-i" aria-hidden="true" />Remove from favorites
            </button>
        </BulkBar>
    {/if}
    <div class="cx-table-frame">
        <table class="cx-table cx-data-table" class:cx-data-table--dense={dense}>
            <thead>
                <tr>
                    <SelectionCell header checked={allState} label="Select all" ontoggle={toggleAll} />
                    <th>Name</th><th>Health</th><th>ID</th><th>Resources</th><th>Network</th><th>Owner</th><th>Created (UTC)</th>
                    <th><span class="db-sr-only">Actions</span></th>
                </tr>
            </thead>
            <tbody>
                {#each visible as row (row.group.id)}
                    <GroupListRowView
                        {row}
                        owner={owners.get(row.group.id)}
                        selected={selection.has(row.group.id)}
                        onSelect={() => toggleRow(row.group.id)}
                        onTogglePin={() => onPin([row.group], !row.group.pinned)}
                        onDelete={() => onDelete(row.group)}
                    />
                {:else}
                    <tr><td></td><td class="cx-soft" colspan="9">No resource groups match the current filters.</td></tr>
                {/each}
            </tbody>
        </table>
    </div>
</section>
