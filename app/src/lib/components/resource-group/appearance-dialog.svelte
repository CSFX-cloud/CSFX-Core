<script lang="ts">
    import {
        updateResourceGroup,
        uploadResourceGroupIconImage,
        deleteResourceGroupIconImage,
        resourceGroupIconImageUrl,
        type ResourceGroup,
    } from "$lib/api/resource-groups";
    import IconPicker from "$lib/components/icon-picker.svelte";
    import FormDrawer from "$lib/components/design-system/form-drawer.svelte";

    let { group, onUpdated }: { group: ResourceGroup | null; onUpdated: (group: ResourceGroup) => void } = $props();

    let dialog = $state<FormDrawer | null>(null);
    let icon = $state("mdi:cube-outline");
    let color = $state("#6366f1");
    let saving = $state(false);
    let error = $state<string | null>(null);
    let uploadingImage = $state(false);
    let imageError = $state<string | null>(null);

    export function open(target: ResourceGroup | null) {
        if (!target) return;
        icon = target.icon;
        color = target.color;
        error = null;
        dialog?.open();
    }

    async function save() {
        if (!group) return;
        saving = true;
        error = null;
        try {
            onUpdated(await updateResourceGroup(group.id, { icon, color }));
            dialog?.close();
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to update appearance";
        } finally {
            saving = false;
        }
    }

    async function uploadImage(file: File) {
        if (!group) return;
        uploadingImage = true;
        imageError = null;
        try {
            onUpdated(await uploadResourceGroupIconImage(group.id, file));
        } catch (e) {
            imageError = e instanceof Error ? e.message : "Failed to upload icon image";
        } finally {
            uploadingImage = false;
        }
    }

    async function removeImage() {
        if (!group) return;
        imageError = null;
        try {
            onUpdated(await deleteResourceGroupIconImage(group.id));
        } catch (e) {
            imageError = e instanceof Error ? e.message : "Failed to remove icon image";
        }
    }
</script>

<FormDrawer bind:this={dialog} title="Edit appearance" onclose={() => (error = null)}>
    {#snippet footer()}
        {#if error}<p class="cx-hint cx-hint--error" style="margin-right: auto">{error}</p>{/if}
        <button class="cx-btn cx-btn--ghost cx-btn--sm" type="button" onclick={() => dialog?.close()}>Cancel</button>
        <button class="cx-btn cx-btn--primary cx-btn--sm" type="button" onclick={save} disabled={saving} aria-busy={saving}>
            {saving ? "Saving" : "Save"}
        </button>
    {/snippet}

    <IconPicker
        bind:icon
        bind:color
        imageUrl={group?.has_icon_image ? `${resourceGroupIconImageUrl(group.id)}?t=${group.updated_at}` : null}
        {uploadingImage}
        {imageError}
        onUploadImage={uploadImage}
        onRemoveImage={removeImage}
    />
</FormDrawer>
