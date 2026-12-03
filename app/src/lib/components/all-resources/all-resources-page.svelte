<script lang="ts">
    import { untrack } from "svelte";
    import { LayoutGrid, Plus } from "@lucide/svelte";
    import { auth } from "$lib/auth/store.svelte";
    import { listResourceGroups, type ResourceGroup } from "$lib/api/resource-groups";
    import { ATTENTION_OPTION } from "$lib/components/design-system/filter-select.svelte";
    import EmptyState from "$lib/components/design-system/empty-state.svelte";
    import ErrorState from "$lib/components/design-system/error-state.svelte";
    import HealthPill from "$lib/components/design-system/health-pill.svelte";
    import PageHeader from "$lib/components/design-system/page-header.svelte";
    import SummaryStrip from "$lib/components/design-system/summary-strip.svelte";
    import { rowNeedsAttention, summarizeRows, summarizeScope } from "$lib/utils/all-resources";
    import { formatUtcTime, pluralize } from "$lib/utils/format";
    import { loadAllResources, type OverviewRow } from "$lib/utils/global-resources";
    import { loadOwnership } from "$lib/utils/ownership";
    import { statusTone } from "$lib/utils/tone";
    import AllResourcesTable from "./all-resources-table.svelte";
    import type { ResourceScope } from "./resource-scopes";

    const SKELETON_ROWS = 6;
    const ICON_SIZE = 24;

    let { scope }: { scope?: ResourceScope } = $props();

    let rows = $state<OverviewRow[]>([]);
    let groups = $state(new Map<string, ResourceGroup>());
    let owners = $state(new Map<string, string>());
    let loading = $state(true);
    let refreshing = $state(false);
    let error = $state<string | null>(null);
    let status = $state("");
    let updatedAt = $state(new Date());

    const summary = $derived(scope ? summarizeScope(rows) : summarizeRows(rows));
    const Icon = $derived(scope?.icon ?? LayoutGrid);
    const attention = $derived(rows.filter(rowNeedsAttention).map((row) => ({ name: row.name, tone: statusTone(row.status ?? "") })));

    async function refresh() {
        if (refreshing) return;
        refreshing = true;
        try {
            const groupList = await listResourceGroups();
            const [loaded, ownership] = await Promise.all([loadAllResources(groupList), loadOwnership()]);
            rows = scope ? loaded.filter((row) => scope.services.includes(row.service)) : loaded;
            owners = ownership.creators;
            groups = new Map(groupList.map((group) => [group.id, group]));
            updatedAt = new Date();
            error = null;
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to load resources";
        } finally {
            refreshing = false;
            loading = false;
        }
    }

    $effect(() => {
        if (auth.user) untrack(refresh);
    });
</script>

<div class="db-content">
    <PageHeader kind={scope ? "Resources" : "Overview"} title={scope?.title ?? "All resources"} description={scope?.description ?? "Every resource across all resource groups"}>
        {#snippet icon()}<Icon size={ICON_SIZE} strokeWidth={1.5} />{/snippet}
        {#snippet actions()}
            <a class="cx-btn cx-btn--primary cx-btn--sm" href="/resource-groups">
                <Plus class="cx-i" aria-hidden="true" />
                {scope?.addLabel ?? "Add resource"}
            </a>
        {/snippet}
        {#snippet meta()}
            {#if rows.length > 0}
                <HealthPill items={attention} pressed={status === ATTENTION_OPTION.value} onclick={() => (status = status === ATTENTION_OPTION.value ? "" : ATTENTION_OPTION.value)} />
                <span>Updated <b>{formatUtcTime(updatedAt)}</b> UTC</span>
            {/if}
        {/snippet}
    </PageHeader>

    {#if error}<ErrorState message={error} onretry={refresh} />{/if}

    {#if loading}
        <div class="db-skeleton-list" aria-hidden="true">
            {#each { length: SKELETON_ROWS } as _, index (index)}<span class="db-skeleton db-skeleton--row"></span>{/each}
        </div>
    {:else if rows.length === 0 && !error}
        <EmptyState icon={Icon} title={scope?.emptyTitle ?? "No resources yet."} description="{scope?.emptyText ?? 'Resources live inside a resource group and join its private network.'} {pluralize(groups.size, 'resource group')} available.">
            <a class="cx-btn cx-btn--primary cx-btn--sm" href="/resource-groups">
                <Plus class="cx-i" aria-hidden="true" />
                {scope?.addLabel ?? "Open resource groups"}
            </a>
        </EmptyState>
    {:else if rows.length > 0}
        <SummaryStrip items={summary} />
        <AllResourcesTable label={scope?.title ?? "All resources"} {rows} {groups} {owners} {refreshing} bind:status onRefresh={refresh} onError={(message) => (error = message)} />
    {/if}
</div>
