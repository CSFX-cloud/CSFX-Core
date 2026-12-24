<script lang="ts">
    import { untrack } from "svelte";
    import { auth } from "$lib/auth/store.svelte";
    import { listNodes } from "$lib/api/nodes";
    import GroupHero from "$lib/components/resource-group/group-hero.svelte";
    import GroupStats from "$lib/components/resource-group/group-stats.svelte";
    import ResourceTable from "$lib/components/resource-group/resource-table.svelte";
    import { useResourceGroupState } from "$lib/components/resource-group/rg-state.svelte";
    import { breadcrumb } from "$lib/components/shell/breadcrumb.svelte";

    const rg = useResourceGroupState();
    const base = `/resource-groups/${rg.rgId}`;

    let nodeNames = $state(new Map<string, string>());

    async function loadNodeNames() {
        const nodes = await listNodes().catch(() => []);
        nodeNames = new Map(nodes.map((node) => [node.id, node.name]));
    }

    $effect(() => {
        if (auth.user) untrack(loadNodeNames);
    });

    $effect(() => {
        breadcrumb.set(rg.group?.name ?? null);
        return () => breadcrumb.set(null);
    });
</script>

<div class="db-content">
    {#if rg.loading}
        <div class="db-skeleton sv-skeleton" aria-hidden="true"></div>
    {:else if !rg.group}
        <p class="cx-hint cx-hint--error">{rg.error ?? "Resource group not found"}</p>
    {:else}
        <GroupHero
            group={rg.group}
            {base}
            health={rg.health}
            resourceCount={rg.workloads.length + rg.volumes.length + rg.buckets.length + rg.clusters.length + rg.databases.length}
            onupdated={(updated) => (rg.group = updated)}
            onerror={(message) => (rg.error = message)}
        />

        {#if rg.error}<p class="cx-hint cx-hint--error">{rg.error}</p>{/if}

        <GroupStats workloads={rg.workloads} volumes={rg.volumes} buckets={rg.buckets} />
        <ResourceTable
            groupId={rg.group.id}
            groupName={rg.group.name}
            {base}
            workloads={rg.workloads}
            volumes={rg.volumes}
            buckets={rg.buckets}
            vaults={rg.vaults}
            sites={rg.sites}
            registries={rg.registries}
            functions={rg.functions}
            gateways={rg.gateways}
            clusters={rg.clusters}
            databases={rg.databases}
            {nodeNames}
            owners={rg.creators}
            onChanged={rg.load}
            onError={(message) => (rg.error = message)}
        />
    {/if}
</div>
