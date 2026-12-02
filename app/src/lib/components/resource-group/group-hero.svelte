<script lang="ts">
    import { Calendar, Check, Copy, Network, Plus, Settings } from "@lucide/svelte";
    import { page } from "$app/state";
    import { updateResourceGroup, type ResourceGroup } from "$lib/api/resource-groups";
    import GroupTile from "$lib/components/resource-group/group-tile.svelte";
    import { favorites } from "$lib/components/shell/favorites.svelte";
    import type { GroupHealth } from "$lib/utils/group-health";
    import { createClipboard } from "$lib/utils/clipboard.svelte";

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
    const inSettings = $derived(page.url.pathname.startsWith(`${base}/settings`));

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
            <GroupTile {group} size="lg" />
            <h1>{group.name}</h1>
            <span class="cx-badge {health.tone ? `cx-badge--${health.tone}` : ''}">{health.label}</span>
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
    <p class="rg-desc">{group.description || "No description"}</p>
    <div class="rg-meta">
        <span class="rg-id">
            {group.id}
            <button class="rg-copy" type="button" aria-label="Copy ID" onclick={() => clipboard.copy(group.id, "id")}>
                {#if clipboard.copiedKey === "id"}<Check class="cx-i" aria-hidden="true" />{:else}<Copy class="cx-i" aria-hidden="true" />{/if}
            </button>
        </span>
        <span><Network class="cx-i" aria-hidden="true" />{group.internal_cidr}</span>
        <span><Calendar class="cx-i" aria-hidden="true" />Created {group.created_at.slice(0, 10)}</span>
    </div>
    <nav class="rg-tabs" aria-label="Sections">
        <a href={base} aria-current={inSettings ? undefined : "page"}>Resources <small>{resourceCount}</small></a>
        <a href="{base}/settings" aria-current={inSettings ? "page" : undefined}>Settings</a>
    </nav>
</section>
