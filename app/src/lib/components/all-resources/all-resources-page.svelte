<script lang="ts">
    import { untrack } from "svelte";
    import { LayoutGrid, Plus } from "@lucide/svelte";
    import { auth } from "$lib/auth/store.svelte";
    import { listResourceGroups, type ResourceGroup } from "$lib/api/resource-groups";
    import { ATTENTION_OPTION } from "$lib/components/design-system/filter-select.svelte";
    import HealthPill from "$lib/components/design-system/health-pill.svelte";
    import PageHeader from "$lib/components/design-system/page-header.svelte";
    import SummaryStrip from "$lib/components/design-system/summary-strip.svelte";
    import { rowNeedsAttention, summarizeRows } from "$lib/utils/all-resources";
    import { formatUtcTime, pluralize } from "$lib/utils/format";
    import { loadAllResources, type OverviewRow } from "$lib/utils/global-resources";
    import { loadOwnership } from "$lib/utils/ownership";
    import { statusTone } from "$lib/utils/tone";
    import AllResourcesTable from "./all-resources-table.svelte";

    const SKELETON_ROWS = 6;
    const ICON_SIZE = 24;

    let rows = $state<OverviewRow[]>([]);
    let groups = $state(new Map<string, ResourceGroup>());
    let owners = $state(new Map<string, string>());
    let loading = $state(true);
    let refreshing = $state(false);
    let error = $state<string | null>(null);
    let status = $state("");
    let updatedAt = $state(new Date());

    const summary = $derived(summarizeRows(rows));
    const attention = $derived(rows.filter(rowNeedsAttention).map((row) => ({ name: row.name, tone: statusTone(row.status ?? "") })));

    async function refresh() {
        if (refreshing) return;
        refreshing = true;
        try {
            const groupList = await listResourceGroups();
            const [loaded, ownership] = await Promise.all([loadAllResources(groupList), loadOwnership()]);
            rows = loaded;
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
    <PageHeader kind="Overview" title="All resources" description="Every resource across all resource groups">
        {#snippet icon()}<LayoutGrid size={ICON_SIZE} strokeWidth={1.5} />{/snippet}
        {#snippet actions()}
            <a class="cx-btn cx-btn--primary cx-btn--sm" href="/resource-groups">
                <Plus class="cx-i" aria-hidden="true" />
                Add resource
            </a>
        {/snippet}
        {#snippet meta()}
            {#if rows.length > 0}
                <HealthPill items={attention} pressed={status === ATTENTION_OPTION.value} onclick={() => (status = status === ATTENTION_OPTION.value ? "" : ATTENTION_OPTION.value)} />
                <span>Updated <b>{formatUtcTime(updatedAt)}</b> UTC</span>
            {/if}
        {/snippet}
    </PageHeader>

    {#if error}<p class="cx-hint cx-hint--error">{error}</p>{/if}

    {#if loading}
        <div class="db-skeleton-list" aria-hidden="true">
            {#each { length: SKELETON_ROWS } as _, index (index)}<span class="db-skeleton db-skeleton--row"></span>{/each}
        </div>
    {:else if rows.length === 0 && !error}
        <section class="cx-stage empty bk-empty" aria-label="No resources yet">
            <div class="cx-stage__canvas"></div>
            <div class="empty__in">
                <span class="glow" aria-hidden="true"><LayoutGrid class="cx-i" /></span>
                <h2>No resources yet.</h2>
                <p>Resources live inside a resource group and join its private network. {pluralize(groups.size, "resource group")} available.</p>
                <a class="cx-btn cx-btn--primary cx-btn--sm" href="/resource-groups" style="margin-top: 8px">
                    <Plus class="cx-i" aria-hidden="true" />
                    Open resource groups
                </a>
            </div>
        </section>
    {:else if rows.length > 0}
        <SummaryStrip items={summary} />
        <AllResourcesTable {rows} {groups} {owners} {refreshing} bind:status onRefresh={refresh} onError={(message) => (error = message)} />
    {/if}
</div>
