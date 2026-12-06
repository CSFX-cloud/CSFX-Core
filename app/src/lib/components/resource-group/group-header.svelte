<script lang="ts">
    import GroupHero from "$lib/components/resource-group/group-hero.svelte";
    import { useResourceGroupState } from "$lib/components/resource-group/rg-state.svelte";

    const rg = useResourceGroupState();
    const base = `/resource-groups/${rg.rgId}`;
</script>

{#if rg.group}
    <div class="db-content" style="flex: none; padding-bottom: 0">
        <GroupHero
            group={rg.group}
            {base}
            health={rg.health}
            resourceCount={rg.workloads.length + rg.volumes.length + rg.buckets.length}
            onupdated={(updated) => (rg.group = updated)}
            onerror={(message) => (rg.error = message)}
        />
    </div>
{/if}
