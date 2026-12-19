<script lang="ts">
    import { Clock, Layers, RefreshCw, Search, Workflow } from "@lucide/svelte";
    import { onMount, type Snippet } from "svelte";
    import { listResourceGroups, type ResourceGroup } from "$lib/api/resource-groups";
    import FilterSelect from "$lib/components/design-system/filter-select.svelte";
    import { PRESET_RANGE_OPTIONS } from "$lib/utils/logs";

    type Props = {
        range: string;
        groupId: string;
        service: string;
        searchText: string;
        searchLabel: string;
        services: string[];
        refreshing: boolean;
        onrefresh: () => void;
        onclear: () => void;
        children?: Snippet;
    };

    let {
        range = $bindable(),
        groupId = $bindable(),
        service = $bindable(),
        searchText = $bindable(),
        searchLabel,
        services,
        refreshing,
        onrefresh,
        onclear,
        children,
    }: Props = $props();

    let groups = $state<ResourceGroup[]>([]);

    const serviceOptions = $derived(services.map((value) => ({ value, label: value })));
    const groupOptions = $derived(groups.map((group) => ({ value: group.id, label: group.name })));

    onMount(async () => {
        groups = await listResourceGroups().catch((): ResourceGroup[] => []);
    });
</script>

<aside class="db-rail" aria-label="Filters">
    <label class="cx-search-field">
        <Search class="cx-i" aria-hidden="true" />
        <input type="search" placeholder={searchLabel} aria-label={searchLabel} bind:value={searchText} />
    </label>

    <div class="db-actions">
        <button class="cx-icon-btn cx-toolbar__icon" type="button" aria-label="Refresh" disabled={refreshing} aria-busy={refreshing} onclick={onrefresh}>
            <RefreshCw class="cx-i {refreshing ? 'db-spin' : ''}" aria-hidden="true" />
        </button>
    </div>

    <FilterSelect block icon={Clock} label="Time range" options={PRESET_RANGE_OPTIONS} allLabel={null} bind:value={range} />
    <FilterSelect block icon={Layers} label="Group" options={groupOptions} allLabel="All groups" bind:value={groupId} />
    <FilterSelect block icon={Workflow} label="Service" options={serviceOptions} allLabel="All services" bind:value={service} />
    {@render children?.()}

    <button class="cx-btn cx-btn--ghost cx-btn--sm" type="button" onclick={onclear}>Clear filters</button>
</aside>
