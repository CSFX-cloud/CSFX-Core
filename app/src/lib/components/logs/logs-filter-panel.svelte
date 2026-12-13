<script lang="ts">
    import { Box, Clock, Download, RefreshCw, Search, Server, Tag, TriangleAlert, Workflow, Zap } from "@lucide/svelte";
    import type { LogsFacets } from "$lib/api/logs";
    import type { Node } from "$lib/api/nodes";
    import FilterSelect from "$lib/components/design-system/filter-select.svelte";
    import { CUSTOM_RANGE, LEVELS, levelMeta, RANGE_OPTIONS } from "$lib/utils/logs";

    type LogKind = "user" | "system";

    type Props = {
        kind: LogKind;
        range: string;
        levels: string[];
        classifications: string[];
        services: string[];
        targetTypes: string[];
        actions: string[];
        agentId: string;
        fromTime: string;
        toTime: string;
        searchText: string;
        refreshing: boolean;
        facets: LogsFacets | null;
        nodes: Node[];
        onclear: () => void;
        onrefresh: () => void;
        onexport: () => void;
    };

    let {
        kind = $bindable(),
        range = $bindable(),
        levels = $bindable(),
        classifications = $bindable(),
        services = $bindable(),
        targetTypes = $bindable(),
        actions = $bindable(),
        agentId = $bindable(),
        fromTime = $bindable(),
        toTime = $bindable(),
        searchText = $bindable(),
        refreshing,
        facets,
        nodes,
        onclear,
        onrefresh,
        onexport,
    }: Props = $props();

    const STREAMS: { value: LogKind; label: string }[] = [
        { value: "system", label: "General" },
        { value: "user", label: "Audit" },
    ];

    const kindCounts = $derived(new Map((facets?.kinds ?? []).map((facet) => [facet.value, facet.count])));
    const levelOptions = $derived(LEVELS.map((level) => ({ value: level, label: levelMeta(level).label, tone: levelMeta(level).tone })));
    const nodeOptions = $derived(nodes.map((node) => ({ value: node.id, label: node.name })));
    const toOptions = (facet: { value: string }[] | undefined) => (facet ?? []).map(({ value }) => ({ value, label: value }));
</script>

<aside class="db-rail" aria-label="Filters">
    <div>
        <h2>Stream</h2>
        <div class="cx-segmented" role="group" aria-label="Stream">
            {#each STREAMS as stream (stream.value)}
                <button type="button" aria-pressed={kind === stream.value} onclick={() => (kind = stream.value)}>
                    {stream.label} {(kindCounts.get(stream.value) ?? 0).toLocaleString()}
                </button>
            {/each}
        </div>
    </div>

    <label class="cx-search-field">
        <Search class="cx-i" aria-hidden="true" />
        <input type="search" placeholder="Search messages" aria-label="Search messages" bind:value={searchText} />
    </label>

    <div class="db-actions">
        <button class="cx-icon-btn cx-toolbar__icon" type="button" aria-label="Refresh" disabled={refreshing} aria-busy={refreshing} onclick={onrefresh}>
            <RefreshCw class="cx-i {refreshing ? 'db-spin' : ''}" aria-hidden="true" />
        </button>
        <button class="cx-btn cx-btn--secondary cx-btn--sm" type="button" onclick={onexport}>
            <Download class="cx-i" aria-hidden="true" />
            Export as CEF
        </button>
    </div>

    <FilterSelect block icon={Clock} label="Time range" options={RANGE_OPTIONS} allLabel={null} bind:value={range} />
    {#if range === CUSTOM_RANGE}
        <input type="datetime-local" class="cx-input lg-input" aria-label="From" bind:value={fromTime} />
        <input type="datetime-local" class="cx-input lg-input" aria-label="To" bind:value={toTime} />
    {/if}

    <FilterSelect block icon={TriangleAlert} label="Severity" options={levelOptions} bind:values={levels} />
    {#if kind === "system"}
        <FilterSelect block icon={Tag} label="Category" options={toOptions(facets?.classifications)} bind:values={classifications} />
        <FilterSelect block icon={Workflow} label="Service" options={toOptions(facets?.services)} bind:values={services} />
        <FilterSelect block icon={Server} label="Node" options={nodeOptions} allLabel="All nodes" bind:value={agentId} />
    {:else}
        <FilterSelect block icon={Box} label="Resource" options={toOptions(facets?.target_types)} bind:values={targetTypes} />
        <FilterSelect block icon={Zap} label="Action" options={toOptions(facets?.actions)} bind:values={actions} />
    {/if}

    <button class="cx-btn cx-btn--ghost cx-btn--sm" type="button" onclick={onclear}>Clear filters</button>
</aside>
