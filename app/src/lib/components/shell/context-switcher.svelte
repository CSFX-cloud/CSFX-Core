<script lang="ts">
    import { ChevronDown } from "@lucide/svelte";
    import { goto } from "$app/navigation";
    import { page } from "$app/state";
    import { listResourceGroups, type ResourceGroup } from "$lib/api/resource-groups";
    import { getOrganization } from "$lib/api/users";
    import { auth } from "$lib/auth/store.svelte";
    import RgIcon from "$lib/components/rg-icon.svelte";

    const MENU_GAP_PX = 4;
    const GROUP_PATH = /^\/resource-groups\/([^/]+)/;

    let organization = $state<string | null>(null);
    let groups = $state<ResourceGroup[]>([]);
    let open = $state(false);
    let trigger = $state<HTMLButtonElement>();
    let position = $state({ top: 0, left: 0 });

    const currentId = $derived(GROUP_PATH.exec(page.url.pathname)?.[1] ?? null);
    const current = $derived(groups.find((group) => group.id === currentId));

    async function load() {
        const [org, list] = await Promise.allSettled([getOrganization(), listResourceGroups()]);
        if (org.status === "fulfilled") organization = org.value.name;
        if (list.status === "fulfilled") groups = [...list.value].sort((a, b) => a.name.localeCompare(b.name));
    }

    $effect(() => {
        if (!auth.user) return;
        void page.url.pathname;
        load();
    });

    function toggle() {
        if (open) {
            open = false;
            return;
        }
        const bounds = trigger?.getBoundingClientRect();
        if (bounds) position = { top: bounds.bottom + MENU_GAP_PX, left: bounds.left };
        open = true;
    }

    function select(href: string) {
        open = false;
        goto(href);
    }

    function closeOnOutside(event: MouseEvent) {
        if (open && !trigger?.contains(event.target as Node)) open = false;
    }

    function closeOnKey(event: KeyboardEvent) {
        if (event.key === "Escape") open = false;
    }
</script>

<svelte:window onclick={closeOnOutside} onkeydown={closeOnKey} onscroll={() => (open = false)} onresize={() => (open = false)} />

<div class="ctx">
    {#if organization}<span class="ctx-org">{organization}<small>Org</small></span>{/if}
    <span class="ctx-sep" aria-hidden="true">/</span>
    <button class="ctx-sw" type="button" aria-haspopup="menu" aria-expanded={open} bind:this={trigger} onclick={toggle}>
        {current?.name ?? "All groups"}<small>Resource group</small>
        <ChevronDown class="cx-i" aria-hidden="true" />
    </button>
</div>

{#if open}
    <div class="am-menu ctx-menu" role="menu" aria-label="Resource groups" style="top: {position.top}px; left: {position.left}px">
        {#each groups as group (group.id)}
            <button class="am-item" type="button" role="menuitem" aria-current={group.id === currentId ? "true" : undefined} onclick={() => select(`/resource-groups/${group.id}`)}>
                <RgIcon id={group.id} icon={group.icon} color={group.color} hasIconImage={group.has_icon_image} size={16} />
                <span class="ctx-menu__name">{group.name}</span>
            </button>
        {/each}
        <button class="am-item ctx-menu__all" type="button" role="menuitem" onclick={() => select("/resource-groups")}>All resource groups</button>
    </div>
{/if}
