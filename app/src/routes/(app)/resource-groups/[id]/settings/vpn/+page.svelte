<script lang="ts">
    import GroupSettingsVpn from "$lib/components/resource-group/group-settings-vpn.svelte";
    import { useResourceGroupState } from "$lib/components/resource-group/rg-state.svelte";
    import SettingsPage from "$lib/components/settings/settings-page.svelte";

    const rg = useResourceGroupState();
</script>

{#if rg.group}
    <SettingsPage title="VPN" description="WireGuard peers that can reach this group's private network.">
        <GroupSettingsVpn groupId={rg.group.id} />
    </SettingsPage>
{/if}
