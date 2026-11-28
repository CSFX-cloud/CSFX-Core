<script lang="ts">
    import GroupSettingsAccess from "$lib/components/resource-group/group-settings-access.svelte";
    import { useResourceGroupState } from "$lib/components/resource-group/rg-state.svelte";
    import SettingsPage from "$lib/components/settings/settings-page.svelte";

    const rg = useResourceGroupState();
</script>

{#if rg.group}
    <SettingsPage title="Members" description="Give people extra permissions inside this resource group only.">
        <GroupSettingsAccess groupId={rg.group.id} />
    </SettingsPage>
{/if}
