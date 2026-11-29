<script lang="ts">
    import GroupSettingsSiteLinks from "$lib/components/resource-group/group-settings-site-links.svelte";
    import { useResourceGroupState } from "$lib/components/resource-group/rg-state.svelte";
    import SettingsPage from "$lib/components/settings/settings-page.svelte";

    const rg = useResourceGroupState();
</script>

{#if rg.group}
    <SettingsPage title="Site-to-site" description="Connect this group to a remote network, such as an office VLAN, over WireGuard.">
        <GroupSettingsSiteLinks group={rg.group} />
    </SettingsPage>
{/if}
