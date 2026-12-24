<script lang="ts">
    import { ChevronLeft, Search } from "@lucide/svelte";
    import EmptyState from "$lib/components/design-system/empty-state.svelte";
    import PageHeader from "$lib/components/design-system/page-header.svelte";
    import PageTabs from "$lib/components/design-system/page-tabs.svelte";
    import { useResourceGroupState } from "$lib/components/resource-group/rg-state.svelte";
    import { breadcrumb } from "$lib/components/shell/breadcrumb.svelte";
    import ServiceIcon from "$lib/components/shell/service-icon.svelte";
    import {
        RESOURCE_CATEGORIES,
        RESOURCE_TYPES,
        type ResourceCategory,
        type ResourceTypeKey,
    } from "$lib/components/resource-group/resource-types";

    type Filter = "all" | ResourceCategory;

    const rg = useResourceGroupState();
    const base = `/resource-groups/${rg.rgId}`;

    let searchText = $state("");
    let filter = $state<Filter>("all");

    const matching = $derived(
        RESOURCE_TYPES.filter((type) => `${type.label} ${type.description}`.toLowerCase().includes(searchText.trim().toLowerCase())),
    );
    const sections = $derived(
        RESOURCE_CATEGORIES.map((category) => ({ ...category, types: matching.filter((type) => type.category === category.id) })).filter(
            (section) => section.types.length > 0 && (filter === "all" || filter === section.id),
        ),
    );
    const tabs = $derived([
        { id: "all" as Filter, label: "All", count: matching.length },
        ...RESOURCE_CATEGORIES.map((category) => ({
            id: category.id as Filter,
            label: category.label,
            count: matching.filter((type) => type.category === category.id).length,
        })),
    ]);

    $effect(() => {
        breadcrumb.set(rg.group ? `${rg.group.name} / Add resource` : null);
        return () => breadcrumb.set(null);
    });

    const ROUTES: Record<ResourceTypeKey, string> = {
        "docker-container": "/add/container",
        "docker-compose": "/add/compose",
        function: "/add/function",
        kubernetes: "/add/kubernetes",
        database: "/add/database",
        vm: "/add/vm",
        "api-gateway": "/add/gateway",
        volume: "/add/volume",
        bucket: "/add/bucket",
        "key-vault": "/add/vault",
        "web-app": "/add/web-app",
        "container-registry": "/add/registry",
    };
</script>

<div class="db-content">
    <PageHeader kind="Add resource" title="Add a resource" description="It joins {rg.group?.name ?? 'the group'}'s network{rg.group ? ` on ${rg.group.internal_cidr}` : ''}.">
        {#snippet actions()}
            <a class="cx-btn cx-btn--secondary cx-btn--sm" href={base}>
                <ChevronLeft class="cx-i" aria-hidden="true" />
                Back to {rg.group?.name ?? "resource group"}
            </a>
        {/snippet}
        <PageTabs {tabs} active={filter} label="Resource categories" onselect={(id) => (filter = id)} />
    </PageHeader>

    <div class="cx-toolbar">
        <label class="cx-search-field">
            <Search class="cx-i" aria-hidden="true" />
            <input type="search" placeholder="Search services" aria-label="Search services" bind:value={searchText} />
        </label>
    </div>

    {#if sections.length === 0}
        <EmptyState icon={Search} title="No resource types match." description="Try a different search term or category." />
    {:else}
        <div class="cx-sections">
            {#each sections as section (section.id)}
                <section class="cx-section" aria-labelledby="ga-{section.id}">
                    <div class="cx-section__head"><div><h2 id="ga-{section.id}">{section.label}</h2></div></div>
                    <div class="cx-choice-grid">
                        {#each section.types as type (type.key)}
                            <a class="cx-choice" href="{base}{ROUTES[type.key]}">
                                <ServiceIcon name={type.service} size="lg" />
                                <span>
                                    <h3>{type.label}</h3>
                                    <p>{type.description}</p>
                                </span>
                            </a>
                        {/each}
                    </div>
                </section>
            {/each}
        </div>
    {/if}
</div>
