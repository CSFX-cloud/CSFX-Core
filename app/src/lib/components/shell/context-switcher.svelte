<script lang="ts">
    import { page } from "$app/state";
    import { listResourceGroups, type ResourceGroup } from "$lib/api/resource-groups";
    import { getOrganization } from "$lib/api/users";
    import { auth } from "$lib/auth/store.svelte";
    import RgIcon from "$lib/components/rg-icon.svelte";
    import CrumbSwitcher from "$lib/components/shell/crumb-switcher.svelte";
    import ServiceIcon from "$lib/components/shell/service-icon.svelte";
    import { loadAllResources, type OverviewRow } from "$lib/utils/global-resources";

    const GROUP_PATH = /^\/resource-groups\/([^/]+)/;
    const RESOURCE_PATH = /^\/resource-groups\/[^/]+\/[^/]+\/([^/]+)/;
    const RESERVED_SEGMENTS = new Set(["access", "activity", "add", "settings"]);

    type ResourceItem = OverviewRow & { href: string };

    let organization = $state<string | null>(null);
    let groups = $state<ResourceGroup[]>([]);
    let resources = $state<ResourceItem[]>([]);

    const currentId = $derived(GROUP_PATH.exec(page.url.pathname)?.[1] ?? null);
    const current = $derived(groups.find((group) => group.id === currentId));
    const resourceId = $derived(RESOURCE_PATH.exec(page.url.pathname)?.[1] ?? null);
    const currentResource = $derived(resources.find((resource) => resource.id === resourceId));
    const inResource = $derived(resourceId !== null && !RESERVED_SEGMENTS.has(page.url.pathname.split("/")[3] ?? ""));
    const groupItems = $derived(groups.map((group) => ({ ...group, href: `/resource-groups/${group.id}` })));

    async function load() {
        const [org, list] = await Promise.allSettled([getOrganization(), listResourceGroups()]);
        if (org.status === "fulfilled") organization = org.value.name;
        if (list.status === "fulfilled") groups = [...list.value].sort((a, b) => a.name.localeCompare(b.name));
    }

    async function loadResources(group: ResourceGroup) {
        const rows = await loadAllResources([group]).catch((): OverviewRow[] => []);
        resources = rows.filter((row): row is ResourceItem => row.groupId === group.id && row.href !== null).sort((a, b) => a.name.localeCompare(b.name));
    }

    $effect(() => {
        if (!auth.user) return;
        void page.url.pathname;
        load();
    });

    $effect(() => {
        if (inResource && current) loadResources(current);
    });
</script>

<div class="ctx">
    {#if organization}<span class="ctx-org">{organization}<small>Org</small></span>{/if}
    <span class="ctx-sep" aria-hidden="true">/</span>
    <CrumbSwitcher label="Resource groups" kind="Resource group" current={current?.name ?? "All groups"} items={groupItems} {currentId} allHref="/resource-groups" allLabel="All resource groups">
        {#snippet icon(group)}
            <RgIcon id={group.id} icon={group.icon} color={group.color} hasIconImage={group.has_icon_image} size={16} />
        {/snippet}
    </CrumbSwitcher>
    {#if inResource && currentResource && current}
        <span class="ctx-sep" aria-hidden="true">/</span>
        <CrumbSwitcher label="Resources" kind={currentResource.kind} current={currentResource.name} items={resources} currentId={resourceId} allHref={`/resource-groups/${current.id}`} allLabel="All resources in {current.name}">
            {#snippet icon(resource)}
                <ServiceIcon name={resource.service} brand={resource.brand} plain />
            {/snippet}
        </CrumbSwitcher>
    {/if}
</div>
