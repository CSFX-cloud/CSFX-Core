<script lang="ts">
    import { untrack } from "svelte";
    import { Boxes } from "@lucide/svelte";
    import { listClusters, type Cluster } from "$lib/api/kubernetes";
    import { listResourceGroups, type ResourceGroup } from "$lib/api/resource-groups";
    import { auth } from "$lib/auth/store.svelte";
    import EmptyState from "$lib/components/design-system/empty-state.svelte";
    import PageHeader from "$lib/components/design-system/page-header.svelte";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";

    let rows = $state<{ group: ResourceGroup; cluster: Cluster }[]>([]);
    let loading = $state(true);
    let error = $state<string | null>(null);

    async function load() {
        try {
            const groups = await listResourceGroups();
            const perGroup = await Promise.all(
                groups.map(async (group) => (await listClusters(group.id)).map((cluster) => ({ group, cluster }))),
            );
            rows = perGroup.flat();
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to load clusters";
        } finally {
            loading = false;
        }
    }

    $effect(() => {
        if (auth.user) untrack(load);
    });
</script>

<div class="db-content">
    <PageHeader kind="Compute" title="Kubernetes" description="Clusters across all resource groups" />
    {#if error}<p class="cx-hint cx-hint--error">{error}</p>{/if}
    {#if loading}
        <div class="db-skeleton sv-skeleton" aria-hidden="true"></div>
    {:else if rows.length === 0}
        <EmptyState icon={Boxes} title="No clusters yet." description="Open a resource group and choose Add resource to create one." />
    {:else}
        <div class="db-scroll">
            <table class="cx-table cx-data-table">
                <thead><tr><th>Cluster</th><th>Status</th><th>Mode</th><th>Version</th><th>Nodes</th><th>Resource group</th></tr></thead>
                <tbody>
                    {#each rows as { group, cluster } (cluster.id)}
                        <tr>
                            <td><a href="/resource-groups/{group.id}/kubernetes/{cluster.id}">{cluster.name}</a></td>
                            <td><StatusIndicator status={cluster.status} title={cluster.status_reason ?? undefined} /></td>
                            <td>{cluster.mode}</td>
                            <td>{cluster.version}</td>
                            <td>{cluster.nodes.length}</td>
                            <td><a href="/resource-groups/{group.id}">{group.name}</a></td>
                        </tr>
                    {/each}
                </tbody>
            </table>
        </div>
    {/if}
</div>
