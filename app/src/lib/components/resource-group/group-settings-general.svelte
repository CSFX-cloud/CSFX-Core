<script lang="ts">
    import { untrack } from "svelte";
    import { updateResourceGroup, type ResourceGroup } from "$lib/api/resource-groups";
    import GroupTile from "$lib/components/resource-group/group-tile.svelte";

    type Props = {
        group: ResourceGroup;
        onupdated: (group: ResourceGroup) => void;
        oneditappearance: () => void;
    };

    let { group, onupdated, oneditappearance }: Props = $props();

    let name = $state(untrack(() => group.name));
    let description = $state(untrack(() => group.description ?? ""));
    let saving = $state(false);
    let error = $state<string | null>(null);

    const changed = $derived(name.trim() !== group.name || description.trim() !== (group.description ?? ""));

    async function save() {
        saving = true;
        error = null;
        try {
            onupdated(await updateResourceGroup(group.id, { name: name.trim(), description: description.trim() }));
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to update resource group";
        } finally {
            saving = false;
        }
    }
</script>

<section class="cx-panel st-panel" aria-labelledby="gs-general">
    <div><h3 id="gs-general">General</h3><p>Name, icon and network of this resource group.</p></div>
    <form
        class="rd-form"
        onsubmit={(event) => {
            event.preventDefault();
            save();
        }}
    >
        <div class="cx-field">
            <span class="cx-label">Icon</span>
            <button class="gd-tile" type="button" aria-label="Edit icon" title="Edit icon" onclick={oneditappearance}>
                <GroupTile {group} size="lg" />
            </button>
        </div>
        <div class="cx-field">
            <label class="cx-label" for="gs-name">Name</label>
            <input class="cx-input" id="gs-name" autocomplete="off" bind:value={name} />
        </div>
        <div class="cx-field">
            <label class="cx-label" for="gs-description">Description</label>
            <input class="cx-input" id="gs-description" autocomplete="off" bind:value={description} />
        </div>
        <div class="cx-field">
            <label class="cx-label" for="gs-network">Network</label>
            <input class="cx-input cx-mono" id="gs-network" value={group.internal_cidr} readonly aria-describedby="gs-network-hint" />
            <p class="cx-hint" id="gs-network-hint">The address range is fixed when the group is created.</p>
        </div>
        {#if error}<p class="cx-hint cx-hint--error">{error}</p>{/if}
        <div class="rd-form-foot">
            <span></span>
            <button class="cx-btn cx-btn--primary cx-btn--sm" type="submit" disabled={saving || !changed || !name.trim()}>
                {saving ? "Saving" : "Save changes"}
            </button>
        </div>
    </form>
</section>
