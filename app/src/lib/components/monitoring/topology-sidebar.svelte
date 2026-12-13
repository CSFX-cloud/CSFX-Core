<script lang="ts">
    import { Activity, Box, Search, Server } from "@lucide/svelte";
    import { Switch } from "$lib/components/ui/switch";
    import FilterSelect from "$lib/components/design-system/filter-select.svelte";

    type Group = { id: string; name: string; color: string; count: number };
    type Counts = { nodes: number; workloads: number; volumes: number };

    type Props = {
        query: string;
        showWorkloads: boolean;
        showVolumes: boolean;
        showTraffic: boolean;
        nodeStatus: string;
        nodeRoles: string[];
        workloadTypes: string[];
        workloadStatuses: string[];
        highlightedGroup: string;
        groups: Group[];
        statuses: string[];
        counts: Counts;
        onreset: () => void;
    };

    const NODE_STATUS_OPTIONS = [
        { value: "online", label: "Online", tone: "success" as const },
        { value: "offline", label: "Offline", tone: "danger" as const },
    ];
    const ROLE_OPTIONS = [
        { value: "master", label: "Master" },
        { value: "worker", label: "Worker" },
        { value: "storage", label: "Storage" },
        { value: "llm", label: "LLM and GPU" },
    ];
    const TYPE_OPTIONS = [
        { value: "container", label: "Containers" },
        { value: "vm", label: "Virtual machines" },
    ];

    let {
        query = $bindable(),
        showWorkloads = $bindable(),
        showVolumes = $bindable(),
        showTraffic = $bindable(),
        nodeStatus = $bindable(),
        nodeRoles = $bindable(),
        workloadTypes = $bindable(),
        workloadStatuses = $bindable(),
        highlightedGroup = $bindable(),
        groups,
        statuses,
        counts,
        onreset,
    }: Props = $props();

    const statusOptions = $derived(statuses.map((status) => ({ value: status, label: status.charAt(0).toUpperCase() + status.slice(1) })));
</script>

<aside class="tp-side" aria-label="Map options">
    <label class="cx-search-field">
        <Search class="cx-i" aria-hidden="true" />
        <input type="search" placeholder="Search map" aria-label="Search nodes and workloads" bind:value={query} />
    </label>

    <div>
        <h2>Layers</h2>
        <div class="tp-opts">
            <div class="tp-switch"><span id="tp-traffic">Live traffic</span><Switch aria-labelledby="tp-traffic" bind:checked={showTraffic} /></div>
            <div class="tp-switch"><span id="tp-workloads">Workloads</span><Switch aria-labelledby="tp-workloads" bind:checked={showWorkloads} /></div>
            <div class="tp-switch" class:is-disabled={!showWorkloads}>
                <span id="tp-volumes">Volumes</span><Switch aria-labelledby="tp-volumes" bind:checked={showVolumes} disabled={!showWorkloads} />
            </div>
        </div>
    </div>

    <div class="tp-filters">
        <h2>Nodes</h2>
        <FilterSelect block icon={Activity} label="Status" options={NODE_STATUS_OPTIONS} bind:value={nodeStatus} />
        <FilterSelect block icon={Server} label="Role" options={ROLE_OPTIONS} bind:values={nodeRoles} />
    </div>

    {#if showWorkloads}
        <div class="tp-filters">
            <h2>Workloads</h2>
            <FilterSelect block icon={Box} label="Type" options={TYPE_OPTIONS} bind:values={workloadTypes} />
            <FilterSelect block icon={Activity} label="Status" options={statusOptions} bind:values={workloadStatuses} />
        </div>
    {/if}

    <div>
        <h2>Resource groups</h2>
        {#each groups as group (group.id)}
            <button class="tp-group" type="button" aria-pressed={highlightedGroup === group.id} onclick={() => (highlightedGroup = highlightedGroup === group.id ? "" : group.id)}>
                <span class="tp-dot" style="background: {group.color}"></span>
                <span class="truncate">{group.name}</span>
                <em>{group.count}</em>
            </button>
        {:else}
            <p class="cx-hint">No resource groups.</p>
        {/each}
    </div>

    <div class="tp-foot">
        <p>{counts.nodes} nodes, {counts.workloads} workloads, {counts.volumes} volumes</p>
        <button class="cx-btn cx-btn--ghost cx-btn--sm" type="button" onclick={onreset}>Reset filters</button>
    </div>
</aside>
