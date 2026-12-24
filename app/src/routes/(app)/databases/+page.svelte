<script lang="ts">
    import { untrack } from "svelte";
    import { DatabaseZap } from "@lucide/svelte";
    import { listDatabases, type ManagedDatabase } from "$lib/api/databases";
    import { listResourceGroups, type ResourceGroup } from "$lib/api/resource-groups";
    import { auth } from "$lib/auth/store.svelte";
    import EmptyState from "$lib/components/design-system/empty-state.svelte";
    import PageHeader from "$lib/components/design-system/page-header.svelte";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import ServiceIcon from "$lib/components/shell/service-icon.svelte";

    let rows = $state<{ group: ResourceGroup; database: ManagedDatabase }[]>([]);
    let loading = $state(true);
    let error = $state<string | null>(null);

    async function load() {
        try {
            const groups = await listResourceGroups();
            const perGroup = await Promise.all(groups.map(async (group) => (await listDatabases(group.id)).map((database) => ({ group, database }))));
            rows = perGroup.flat();
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to load databases";
        } finally {
            loading = false;
        }
    }

    $effect(() => {
        if (auth.user) untrack(load);
    });
</script>

<div class="db-content">
    <PageHeader kind="Data & storage" title="Databases" description="Managed PostgreSQL across all resource groups">
        {#snippet icon()}<ServiceIcon name="sql-database" plain />{/snippet}
    </PageHeader>
    {#if error}<p class="cx-hint cx-hint--error">{error}</p>{/if}
    {#if loading}
        <div class="db-skeleton sv-skeleton" aria-hidden="true"></div>
    {:else if rows.length === 0}
        <EmptyState icon={DatabaseZap} title="No databases yet." description="Open a resource group and choose Add resource to create one." />
    {:else}
        <div class="db-scroll">
            <table class="cx-table cx-data-table">
                <thead><tr><th>Database</th><th>Status</th><th>Version</th><th>Replicas</th><th>Backups</th><th>Resource group</th></tr></thead>
                <tbody>
                    {#each rows as { group, database } (database.id)}
                        <tr>
                            <td><a href="/resource-groups/{group.id}/databases/{database.id}">{database.name}</a></td>
                            <td><StatusIndicator status={database.status} title={database.status_reason ?? undefined} /></td>
                            <td>{database.version}</td>
                            <td>{database.replicas}</td>
                            <td>{database.backup_retention_days > 0 ? `${database.backup_retention_days} days` : "off"}</td>
                            <td><a href="/resource-groups/{group.id}">{group.name}</a></td>
                        </tr>
                    {/each}
                </tbody>
            </table>
        </div>
    {/if}
</div>
