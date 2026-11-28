<script lang="ts">
    import { ChevronLeft } from "@lucide/svelte";
    import { goto } from "$app/navigation";
    import { deleteResourceGroup } from "$lib/api/resource-groups";
    import AppearanceDialog from "$lib/components/resource-group/appearance-dialog.svelte";
    import DeleteDialog from "$lib/components/resource-group/delete-dialog.svelte";
    import GroupSettingsAccess from "$lib/components/resource-group/group-settings-access.svelte";
    import GroupSettingsGeneral from "$lib/components/resource-group/group-settings-general.svelte";
    import GroupSettingsVpn from "$lib/components/resource-group/group-settings-vpn.svelte";
    import { useResourceGroupState } from "$lib/components/resource-group/rg-state.svelte";
    import { breadcrumb } from "$lib/components/shell/breadcrumb.svelte";
    import { groupDeletePreview, loadGroupInventory, stopAndWait } from "$lib/utils/delete-preview";

    const rg = useResourceGroupState();
    const base = `/resource-groups/${rg.rgId}`;

    let appearanceDialog = $state<AppearanceDialog | null>(null);
    let deleteDialog = $state<DeleteDialog | null>(null);

    function deleteGroup() {
        const group = rg.group;
        if (!group) return;
        deleteDialog?.open({
            title: `Delete ${group.name}`,
            name: group.name,
            requireStop: true,
            load: async () => groupDeletePreview(await loadGroupInventory(group.id), group.internal_cidr),
            run: async (preview, stopRunning) => {
                if (stopRunning) await stopAndWait(group.id, preview.running);
                await deleteResourceGroup(group.id);
                await goto("/resource-groups");
            },
        });
    }

    $effect(() => {
        breadcrumb.set(rg.group ? `${rg.group.name} / Settings` : null);
        return () => breadcrumb.set(null);
    });
</script>

<DeleteDialog bind:this={deleteDialog} />
<AppearanceDialog bind:this={appearanceDialog} group={rg.group} onUpdated={(updated) => (rg.group = updated)} />

<div class="db-content">
    {#if rg.loading}
        <div class="db-skeleton sv-skeleton" aria-hidden="true"></div>
    {:else if !rg.group}
        <p class="cx-hint cx-hint--error">{rg.error ?? "Resource group not found"}</p>
    {:else}
        <section class="cx-stage" aria-label="Settings of {rg.group.name}">
            <div class="cx-stage__canvas"></div>
            <div class="cp-head">
                <div style="display: grid; gap: 14px">
                    <a class="ga-back" href={base}>
                        <ChevronLeft class="cx-i" aria-hidden="true" />
                        Back to {rg.group.name}
                    </a>
                    <div class="cp-title">
                        <div>
                            <h1>Settings</h1>
                            <p>{rg.group.name} · {rg.group.internal_cidr}</p>
                        </div>
                    </div>
                </div>
            </div>
        </section>

        <GroupSettingsGeneral group={rg.group} onupdated={(updated) => (rg.group = updated)} oneditappearance={() => appearanceDialog?.open(rg.group)} />
        <GroupSettingsAccess />
        <GroupSettingsVpn groupId={rg.group.id} />

        <section class="cx-panel st-panel" aria-labelledby="gs-danger">
            <div><h3 id="gs-danger">Delete resource group</h3><p>Removes the group, its resources and its private network. This cannot be undone.</p></div>
            <div>
                <button class="cx-btn cx-btn--secondary cx-btn--sm nd-danger" type="button" onclick={deleteGroup}>Delete group</button>
            </div>
        </section>
    {/if}
</div>
