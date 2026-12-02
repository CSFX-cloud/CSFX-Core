<script lang="ts">
    import { Check, Copy, Plus, Settings } from "@lucide/svelte";
    import { page } from "$app/state";
    import { updateResourceGroup, type ResourceGroup } from "$lib/api/resource-groups";
    import { useResourceGroupState } from "$lib/components/resource-group/rg-state.svelte";
    import ResourceStatus from "$lib/components/resource-group/resource-status.svelte";
    import RgIcon from "$lib/components/rg-icon.svelte";
    import { favorites } from "$lib/components/shell/favorites.svelte";
    import type { GroupHealth } from "$lib/utils/group-health";
    import { createClipboard } from "$lib/utils/clipboard.svelte";
    import { formatUtc } from "$lib/utils/format";

    const ICON_SIZE = 26;

    type Props = {
        group: ResourceGroup;
        base: string;
        health: GroupHealth;
        resourceCount: number;
        onupdated: (group: ResourceGroup) => void;
        onerror: (message: string) => void;
    };

    let { group, base, health, resourceCount, onupdated, onerror }: Props = $props();

    const clipboard = createClipboard();
    const rg = useResourceGroupState();
    const creator = $derived(rg.creators.get(group.id));
    const tabs = $derived([
        { href: base, label: "Resources", count: resourceCount },
        { href: `${base}/access`, label: "Access", count: rg.users.length || undefined },
        { href: `${base}/activity`, label: "Activity", count: undefined },
        { href: `${base}/settings`, label: "Settings", count: undefined },
    ]);
    const currentTab = $derived(tabs.filter((tab) => page.url.pathname.startsWith(tab.href)).sort((a, b) => b.href.length - a.href.length)[0]);

    async function togglePin() {
        try {
            const updated = await updateResourceGroup(group.id, { pinned: !group.pinned });
            favorites.sync(updated);
            onupdated(updated);
        } catch (e) {
            onerror(e instanceof Error ? e.message : "Failed to update resource group");
        }
    }
</script>

<section class="rg-bar" aria-label="Resource group {group.name}">
    <div class="rg-bar__row">
        <div class="rg-title">
            <span class="rg-hic" aria-hidden="true">
                <RgIcon id={group.id} icon={group.icon} color={group.color} hasIconImage={group.has_icon_image} size={ICON_SIZE} />
            </span>
            <div>
                <p class="rg-kind">Resource group</p>
                <div class="rg-title__row">
                    <h1>{group.name}</h1>
                    <ResourceStatus tone={health.tone} label={health.label} />
                </div>
                {#if group.description}<p class="rg-desc">{group.description}</p>{/if}
            </div>
        </div>
        <div class="db-actions">
            <button class="cx-icon-btn rg-pin-btn" type="button" aria-pressed={group.pinned} aria-label={group.pinned ? "Remove from favorites" : "Add to favorites"} title={group.pinned ? "Remove from favorites" : "Add to favorites"} onclick={togglePin}>
                <Plus class="cx-i rg-pin-btn__plus" aria-hidden="true" />
                <Check class="cx-i rg-pin-btn__check" aria-hidden="true" />
            </button>
            <a class="cx-btn cx-btn--secondary cx-btn--sm" href="{base}/settings">
                <Settings class="cx-i" aria-hidden="true" />
                Settings
            </a>
            <a class="cx-btn cx-btn--primary cx-btn--sm" href="{base}/add">
                <Plus class="cx-i" aria-hidden="true" />
                Add resource
            </a>
        </div>
    </div>
    <div class="rg-meta">
        <span class="rg-id">
            {group.id}
            <button class="rg-copy" type="button" aria-label="Copy ID" onclick={() => clipboard.copy(group.id, "id")}>
                {#if clipboard.copiedKey === "id"}<Check class="cx-i" aria-hidden="true" />{:else}<Copy class="cx-i" aria-hidden="true" />{/if}
            </button>
        </span>
        <span>Network <b>{group.internal_cidr}</b></span>
        {#if creator}<span>Owner <b>{creator}</b></span>{/if}
        <span>Created <b>{formatUtc(group.created_at)} UTC</b>{creator ? ` by ${creator}` : ""}</span>
    </div>
    <nav class="rg-tabs" aria-label="Sections">
        {#each tabs as tab (tab.href)}
            <a href={tab.href} aria-current={tab === currentTab ? "page" : undefined}>{tab.label}{#if tab.count !== undefined} <small>{tab.count}</small>{/if}</a>
        {/each}
    </nav>
</section>
