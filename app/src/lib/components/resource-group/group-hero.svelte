<script lang="ts">
    import { Calendar, Check, Network, Plus, Settings } from "@lucide/svelte";
    import { updateResourceGroup, type ResourceGroup } from "$lib/api/resource-groups";
    import GroupTile from "$lib/components/resource-group/group-tile.svelte";
    import { favorites } from "$lib/components/shell/favorites.svelte";
    import type { GroupHealth } from "$lib/utils/group-health";

    type Props = {
        group: ResourceGroup;
        base: string;
        health: GroupHealth;
        onupdated: (group: ResourceGroup) => void;
        onerror: (message: string) => void;
    };

    let { group, base, health, onupdated, onerror }: Props = $props();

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

<section class="cx-stage" aria-label="Resource group {group.name}">
    <div class="cx-stage__canvas"></div>
    <div class="gd-head">
        <div class="gd-id">
            <GroupTile {group} size="lg" />
            <div style="min-width: 0">
                <div class="gd-title">
                    <h1 class="gd-name">{group.name}</h1>
                    <span class="cx-badge {health.tone ? `cx-badge--${health.tone}` : ''}">{health.label}</span>
                </div>
                <p class="gd-desc">{group.description || "No description"}</p>
                <div class="gd-meta">
                    <span><Network class="cx-i" aria-hidden="true" />{group.internal_cidr}</span>
                    <span><Calendar class="cx-i" aria-hidden="true" />Created {group.created_at.slice(0, 10)}</span>
                </div>
            </div>
        </div>
        <div class="db-actions">
            <button class="cx-icon-btn rg-pin-btn" type="button" aria-pressed={group.pinned} aria-label={group.pinned ? "Remove from favorites" : "Add to favorites"} title={group.pinned ? "Remove from favorites" : "Add to favorites"} onclick={togglePin}>
                <Plus class="cx-i rg-pin-btn__plus" aria-hidden="true" />
                <Check class="cx-i rg-pin-btn__check" aria-hidden="true" />
            </button>
            <a class="cx-icon-btn" href="{base}/settings" aria-label="Group settings" title="Group settings">
                <Settings class="cx-i" aria-hidden="true" />
            </a>
            <a class="cx-btn cx-btn--primary cx-btn--sm" href="{base}/add">
                <Plus class="cx-i" aria-hidden="true" />
                Add resource
            </a>
        </div>
    </div>
</section>
