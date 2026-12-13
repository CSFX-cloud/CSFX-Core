<script lang="ts">
    import type { Snippet } from "svelte";
    import { ChevronLeft } from "@lucide/svelte";
    import { useResourceGroupState } from "$lib/components/resource-group/rg-state.svelte";
    import { RESOURCE_TYPES, type ResourceTypeKey } from "$lib/components/resource-group/resource-types";
    import { breadcrumb } from "$lib/components/shell/breadcrumb.svelte";
    import PageHeader from "$lib/components/design-system/page-header.svelte";
    import ServiceIcon from "$lib/components/shell/service-icon.svelte";

    let { type, title, children }: { type: ResourceTypeKey; title: string; children: Snippet } = $props();

    const rg = useResourceGroupState();
    const resource = $derived(RESOURCE_TYPES.find((candidate) => candidate.key === type));

    $effect(() => {
        breadcrumb.set(rg.group ? `${rg.group.name} / Add resource` : null);
        return () => breadcrumb.set(null);
    });
</script>

<div class="db-content">
    <PageHeader kind="Add resource" {title} description="into {rg.group?.name ?? 'resource group'}{rg.group ? ` · ${rg.group.internal_cidr}` : ''}">
        {#snippet icon()}{#if resource}<ServiceIcon name={resource.service} plain />{/if}{/snippet}
        {#snippet actions()}
            <a class="cx-btn cx-btn--secondary cx-btn--sm" href="/resource-groups/{rg.rgId}/add">
                <ChevronLeft class="cx-i" aria-hidden="true" />
                Back to add resource
            </a>
        {/snippet}
    </PageHeader>

    <section class="cx-surface" aria-label={title}>
        {@render children()}
    </section>
</div>
