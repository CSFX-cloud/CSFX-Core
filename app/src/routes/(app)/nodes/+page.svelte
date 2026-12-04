<script lang="ts">
    import { untrack } from "svelte";
    import { Plus, Server, ServerOff } from "@lucide/svelte";
    import { auth } from "$lib/auth/store.svelte";
    import { getClusterStats, listNodes, type ClusterStats, type Node } from "$lib/api/nodes";
    import EmptyState from "$lib/components/design-system/empty-state.svelte";
    import ErrorState from "$lib/components/design-system/error-state.svelte";
    import HealthPill from "$lib/components/design-system/health-pill.svelte";
    import PageHeader from "$lib/components/design-system/page-header.svelte";
    import SummaryStrip from "$lib/components/design-system/summary-strip.svelte";
    import AddNodeDialog from "$lib/components/nodes/add-node-dialog.svelte";
    import NodesTable from "$lib/components/nodes/nodes-table.svelte";
    import { formatUtcTime } from "$lib/utils/format";
    import { clusterSummaryItems, isInMaintenance } from "$lib/utils/nodes";
    import { isAttentionTone, statusTone } from "$lib/utils/tone";

    const STATS_INTERVAL_MS = 10_000;
    const SKELETON_ROWS = 4;
    const ICON_SIZE = 24;

    let nodes = $state<Node[]>([]);
    let stats = $state<ClusterStats | null>(null);
    let loading = $state(true);
    let refreshing = $state(false);
    let error = $state<string | null>(null);
    let updatedAt = $state(new Date());
    let addNodeDialog = $state<ReturnType<typeof AddNodeDialog> | null>(null);

    const attention = $derived(
        nodes.flatMap((node) => {
            if (isAttentionTone(statusTone(node.status))) return [{ name: node.name, tone: statusTone(node.status) }];
            return isInMaintenance(node) || node.cordoned ? [{ name: node.name, tone: "warning" as const }] : [];
        }),
    );

    async function refreshStats() {
        try {
            stats = await getClusterStats();
            updatedAt = new Date();
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to load cluster stats";
        }
    }

    async function refresh() {
        if (refreshing) return;
        refreshing = true;
        try {
            [nodes] = await Promise.all([listNodes(), refreshStats()]);
            error = null;
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to load nodes";
        } finally {
            refreshing = false;
            loading = false;
        }
    }

    $effect(() => {
        if (!auth.user) return;
        untrack(refresh);
        const timer = setInterval(refreshStats, STATS_INTERVAL_MS);
        return () => clearInterval(timer);
    });
</script>

<div class="db-content">
    <PageHeader kind="Hardware" title="Nodes" description="Every hypervisor in this cluster">
        {#snippet icon()}<Server size={ICON_SIZE} strokeWidth={1.5} />{/snippet}
        {#snippet actions()}
            <button class="cx-btn cx-btn--primary cx-btn--sm" type="button" onclick={() => addNodeDialog?.open()}>
                <Plus class="cx-i" aria-hidden="true" />
                Add node
            </button>
        {/snippet}
        {#snippet meta()}
            {#if nodes.length > 0}
                <HealthPill items={attention} />
                <span>Updated <b>{formatUtcTime(updatedAt)}</b> UTC</span>
            {/if}
        {/snippet}
    </PageHeader>

    {#if error}<ErrorState message={error} onretry={refresh} />{/if}

    {#if loading}
        <div class="db-skeleton-list" aria-hidden="true">
            {#each { length: SKELETON_ROWS } as _, index (index)}<span class="db-skeleton db-skeleton--row"></span>{/each}
        </div>
    {:else if nodes.length === 0 && !error}
        <EmptyState icon={ServerOff} title="No nodes registered." description="Create a join token and run the agent on a machine to add it to this cluster.">
            <button class="cx-btn cx-btn--primary cx-btn--sm" type="button" onclick={() => addNodeDialog?.open()}>
                <Plus class="cx-i" aria-hidden="true" />
                Add node
            </button>
        </EmptyState>
    {:else if nodes.length > 0}
        {#if stats}<SummaryStrip items={clusterSummaryItems(stats)} label="Cluster capacity" />{/if}
        <NodesTable {nodes} metrics={stats?.nodes ?? []} {refreshing} onRefresh={refresh} />
    {/if}
</div>

<AddNodeDialog bind:this={addNodeDialog} />
