<script lang="ts">
    import { ChevronLeft } from "@lucide/svelte";
    import { goto } from "$app/navigation";
    import PageHeader from "$lib/components/design-system/page-header.svelte";
    import ComposeEditor from "$lib/components/resource-group/compose-editor.svelte";
    import { useResourceGroupState } from "$lib/components/resource-group/rg-state.svelte";
    import { breadcrumb } from "$lib/components/shell/breadcrumb.svelte";
    import ServiceIcon from "$lib/components/shell/service-icon.svelte";

    const rg = useResourceGroupState();
    const addHref = `/resource-groups/${rg.rgId}/add`;

    async function done() {
        await rg.load();
        goto(`/resource-groups/${rg.rgId}`);
    }

    $effect(() => {
        breadcrumb.set(rg.group ? `${rg.group.name} / Add resource` : null);
        return () => breadcrumb.set(null);
    });
</script>

<div class="db-content">
    <PageHeader kind="Add resource" title="Deploy a Compose stack" description="Into {rg.group?.name ?? 'the resource group'}{rg.group ? ` on ${rg.group.internal_cidr}` : ''}.">
        {#snippet icon()}<ServiceIcon name="docker-compose" size="xl" />{/snippet}
        {#snippet actions()}
            <a class="cx-btn cx-btn--secondary cx-btn--sm" href={addHref}>
                <ChevronLeft class="cx-i" aria-hidden="true" />
                Back to add resource
            </a>
        {/snippet}
    </PageHeader>

    <ComposeEditor rgId={rg.rgId} groupName={rg.group?.name ?? "the group"} onDone={done} oncancel={() => goto(addHref)} />
</div>
