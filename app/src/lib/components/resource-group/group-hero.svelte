<script lang="ts">
    import { Check, Plus, Settings } from "@lucide/svelte";
    import { page } from "$app/state";
    import { updateResourceGroup, type ResourceGroup } from "$lib/api/resource-groups";
    import { useResourceGroupState } from "$lib/components/resource-group/rg-state.svelte";
    import CopyableId from "$lib/components/design-system/copyable-id.svelte";
    import PageHeader from "$lib/components/design-system/page-header.svelte";
    import PageTabs from "$lib/components/design-system/page-tabs.svelte";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import RgIcon from "$lib/components/rg-icon.svelte";
    import { favorites } from "$lib/components/shell/favorites.svelte";
    import type { GroupHealth } from "$lib/utils/group-health";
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

    const rg = useResourceGroupState();
    const creator = $derived(rg.creators.get(group.id));
    const tabs = $derived([
        { href: base, label: "Resources", count: resourceCount },
        { href: `${base}/access`, label: "Access", count: rg.users.length || undefined },
        { href: `${base}/activity`, label: "Activity", count: undefined },
        { href: `${base}/settings`, label: "Settings", count: undefined },
    ]);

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

<PageHeader kind="Resource group" title={group.name} description={group.description}>
    {#snippet icon()}
        <RgIcon id={group.id} icon={group.icon} color={group.color} hasIconImage={group.has_icon_image} size={ICON_SIZE} />
    {/snippet}
    {#snippet status()}
        <StatusIndicator tone={health.tone} label={health.label} />
    {/snippet}
    {#snippet actions()}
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
    {/snippet}
    {#snippet meta()}
        <CopyableId id={group.id} />
        <span>Network <b>{group.internal_cidr}</b></span>
        {#if creator}<span>Owner <b>{creator}</b></span>{/if}
        <span>Created <b>{formatUtc(group.created_at)} UTC</b>{creator ? ` by ${creator}` : ""}</span>
    {/snippet}
    <PageTabs {tabs} pathname={page.url.pathname} />
</PageHeader>
