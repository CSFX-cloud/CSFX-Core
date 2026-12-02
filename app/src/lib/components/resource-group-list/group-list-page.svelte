<script lang="ts">
    import { untrack } from "svelte";
    import { Layers, Plus } from "@lucide/svelte";
    import type { ResourceGroup } from "$lib/api/resource-groups";
    import { auth } from "$lib/auth/store.svelte";
    import { ATTENTION_OPTION } from "$lib/components/design-system/filter-select.svelte";
    import HealthPill from "$lib/components/design-system/health-pill.svelte";
    import PageHeader from "$lib/components/design-system/page-header.svelte";
    import SummaryStrip from "$lib/components/design-system/summary-strip.svelte";
    import CreateGroupDialog from "$lib/components/resource-group/create-group-dialog.svelte";
    import DeleteDialog from "$lib/components/resource-group/delete-dialog.svelte";
    import { favorites } from "$lib/components/shell/favorites.svelte";
    import { groupDeleteTarget } from "$lib/utils/delete-preview";
    import { formatUtcTime } from "$lib/utils/format";
    import { loadGroupList, summarizeGroups, type GroupListRow } from "$lib/utils/group-list";
    import { loadOwnership } from "$lib/utils/ownership";
    import { isAttentionTone } from "$lib/utils/tone";
    import GroupListTable from "./group-list-table.svelte";

    const SKELETON_ROWS = 4;
    const ICON_SIZE = 24;

    let rows = $state<GroupListRow[]>([]);
    let owners = $state(new Map<string, string>());
    let complete = $state(true);
    let loading = $state(true);
    let refreshing = $state(false);
    let error = $state<string | null>(null);
    let createDialog = $state<CreateGroupDialog | null>(null);
    let deleteDialog = $state<DeleteDialog | null>(null);
    let health = $state("");
    let updatedAt = $state(new Date());

    const summary = $derived(summarizeGroups(rows));
    const attention = $derived(rows.filter((row) => isAttentionTone(row.health.tone)).map((row) => ({ name: row.group.name, tone: row.health.tone })));

    async function refresh() {
        if (refreshing) return;
        refreshing = true;
        try {
            const [list, ownership] = await Promise.all([loadGroupList(), loadOwnership()]);
            ({ rows, complete } = list);
            owners = ownership.creators;
            updatedAt = new Date();
            error = null;
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to load resource groups";
        } finally {
            refreshing = false;
            loading = false;
        }
    }

    async function setPinned(groups: ResourceGroup[], pinned: boolean) {
        try {
            const updated = new Map((await Promise.all(groups.map((group) => favorites.pin(group, pinned)))).map((group) => [group.id, group]));
            rows = rows.map((row) => ({ ...row, group: updated.get(row.group.id) ?? row.group }));
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to update resource group";
        }
    }

    $effect(() => {
        if (auth.user) untrack(refresh);
    });
</script>

{#snippet createButton()}
    <button class="cx-btn cx-btn--primary cx-btn--sm" type="button" onclick={() => createDialog?.open()}>
        <Plus class="cx-i" aria-hidden="true" />
        Create resource group
    </button>
{/snippet}

<div class="db-content">
    <PageHeader kind="Resources" title="Resource groups" description="Isolated namespaces, each with its own private network">
        {#snippet icon()}<Layers size={ICON_SIZE} strokeWidth={1.5} />{/snippet}
        {#snippet actions()}{@render createButton()}{/snippet}
        {#snippet meta()}
            {#if rows.length > 0}
                <HealthPill items={attention} pressed={health === ATTENTION_OPTION.value} onclick={() => (health = health === ATTENTION_OPTION.value ? "" : ATTENTION_OPTION.value)} />
                <span>Updated <b>{formatUtcTime(updatedAt)}</b> UTC</span>
            {/if}
        {/snippet}
    </PageHeader>

    {#if error}<p class="cx-hint cx-hint--error">{error}</p>{/if}
    {#if !complete}<p class="cx-hint">Some resources could not be loaded. Counts and health may be incomplete.</p>{/if}

    {#if loading}
        <div class="db-skeleton-list" aria-hidden="true">
            {#each { length: SKELETON_ROWS } as _, index (index)}<span class="db-skeleton db-skeleton--row"></span>{/each}
        </div>
    {:else if rows.length === 0 && !error}
        <section class="cx-stage empty bk-empty" aria-label="No resource groups yet">
            <div class="cx-stage__canvas"></div>
            <div class="empty__in">
                <span class="glow" aria-hidden="true"><Layers class="cx-i" /></span>
                <h2>No resource groups yet.</h2>
                <p>A resource group is an isolated namespace with its own private network. Create one to start adding resources.</p>
                {@render createButton()}
            </div>
        </section>
    {:else if rows.length > 0}
        <SummaryStrip items={summary} />
        <GroupListTable
            {rows}
            {owners}
            {refreshing}
            bind:health
            onRefresh={refresh}
            onPin={setPinned}
            onDelete={(group) => deleteDialog?.open(groupDeleteTarget(group, refresh))}
        />
    {/if}
</div>

<CreateGroupDialog bind:this={createDialog} oncreated={refresh} />
<DeleteDialog bind:this={deleteDialog} />
