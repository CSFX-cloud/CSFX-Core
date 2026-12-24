<script lang="ts">
    import { goto } from "$app/navigation";
    import FunctionQuotaPanel from "$lib/components/function/function-quota-panel.svelte";
    import AppearanceDialog from "$lib/components/resource-group/appearance-dialog.svelte";
    import DeleteDialog from "$lib/components/resource-group/delete-dialog.svelte";
    import GroupSettingsGeneral from "$lib/components/resource-group/group-settings-general.svelte";
    import { useResourceGroupState } from "$lib/components/resource-group/rg-state.svelte";
    import SettingsPage from "$lib/components/settings/settings-page.svelte";
    import { groupDeleteTarget } from "$lib/utils/delete-preview";

    const rg = useResourceGroupState();

    let appearanceDialog = $state<AppearanceDialog | null>(null);
    let deleteDialog = $state<DeleteDialog | null>(null);

    function deleteGroup() {
        const group = rg.group;
        if (!group) return;
        deleteDialog?.open(groupDeleteTarget(group, () => goto("/resource-groups")));
    }
</script>

<DeleteDialog bind:this={deleteDialog} />
<AppearanceDialog bind:this={appearanceDialog} group={rg.group} onUpdated={(updated) => (rg.group = updated)} />

{#if rg.group}
    <SettingsPage title="General" description="Name, icon and network of this resource group.">
        <GroupSettingsGeneral group={rg.group} onupdated={(updated) => (rg.group = updated)} oneditappearance={() => appearanceDialog?.open(rg.group)} />

        <FunctionQuotaPanel rgId={rg.rgId} />

        <section class="cx-panel st-panel" aria-labelledby="gs-danger">
            <div><h3 id="gs-danger">Delete resource group</h3><p>Removes the group, its resources and its private network. This cannot be undone.</p></div>
            <div>
                <button class="cx-btn cx-btn--secondary cx-btn--sm nd-danger" type="button" onclick={deleteGroup}>Delete group</button>
            </div>
        </section>
    </SettingsPage>
{/if}
