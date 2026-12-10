<script lang="ts">
    import { onMount } from "svelte";
    import SettingsPage from "$lib/components/settings/settings-page.svelte";
    import SettingsSection from "$lib/components/settings/settings-section.svelte";
    import SshApprovals from "$lib/components/settings/ssh-approvals.svelte";
    import { RESOURCE_NAV } from "$lib/components/shell/navigation";
    import { FAVORITES_ENTRY, sidebarPreferences } from "$lib/components/shell/sidebar-preferences.svelte";
    import Switch from "$lib/components/shell/switch.svelte";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import { auth } from "$lib/auth/store.svelte";
    import { getSshAccess, setSshAccess, type SshAccess } from "$lib/auth/api";
    import { theme, type ThemePreference } from "$lib/utils/theme.svelte";

    const THEME_OPTIONS: { value: ThemePreference; label: string }[] = [
        { value: "system", label: "System" },
        { value: "light", label: "Light" },
        { value: "dark", label: "Dark" },
    ];

    const SIDEBAR_ENTRIES = [
        ...RESOURCE_NAV.map((item) => ({ key: item.href, label: item.title })),
        { key: FAVORITES_ENTRY, label: "Favorites" },
    ];

    let error = $state<string | null>(null);

    const SSH_DURATIONS: { label: string; hours: number | null }[] = [
        { label: "1 hour", hours: 1 },
        { label: "8 hours", hours: 8 },
        { label: "24 hours", hours: 24 },
        { label: "Until disabled", hours: null },
    ];

    let ssh = $state<SshAccess | null>(null);
    let sshSaving = $state(false);
    let sshHours = $state<number | null>(8);

    async function loadSsh() {
        try {
            ssh = await getSshAccess();
        } catch {
            ssh = null;
        }
    }

    async function updateSsh(enabled: boolean) {
        sshSaving = true;
        try {
            ssh = await setSshAccess(enabled, sshHours);
            error = null;
        } catch (e) {
            error = e instanceof Error ? e.message : "failed to save setting";
        } finally {
            sshSaving = false;
        }
    }

    function describeExpiry(access: SshAccess): string {
        if (!access.expires_at) return "Open until you disable it.";
        return `Open until ${new Date(access.expires_at).toLocaleString()}.`;
    }

    onMount(loadSsh);
</script>

<SettingsPage title="General" description="Cluster-wide preferences." {error}>
    <SettingsSection id="st-look" title="Appearance" description="System follows your device setting. Applies to this browser only.">
        <div class="st-split">
            <span>Theme</span>
            <div class="cx-segmented" role="group" aria-label="Theme">
                {#each THEME_OPTIONS as option (option.value)}
                    <button type="button" aria-pressed={theme.preference === option.value} onclick={() => theme.set(option.value)}>{option.label}</button>
                {/each}
            </div>
        </div>
    </SettingsSection>

    <SettingsSection id="st-sidebar" title="Sidebar" description="Choose which resources show up in the navigation. Applies to this browser only.">
        {#each SIDEBAR_ENTRIES as entry (entry.key)}
            <div class="st-split">
                <span>{entry.label}</span>
                <Switch checked={sidebarPreferences.isVisible(entry.key)} label="Show {entry.label}" onchange={(visible) => sidebarPreferences.setVisible(entry.key, visible)} />
            </div>
        {/each}
    </SettingsSection>

    {#if ssh}
        <SettingsSection
            id="st-ssh"
            title="SSH access"
            description="Closed by default. When open, administrators sign in as user csfx with a 15 minute certificate for one node, issued by csfx ssh connect. Keys and passwords alone are never accepted."
        >
            <div class="st-split">
                <span>Status</span>
                <StatusIndicator tone={ssh.effective ? "warning" : ""} label={ssh.effective ? "Open" : "Closed"} />
            </div>
            {#if ssh.effective}
                <div class="st-split">
                    <p class="st-note" style="flex: 1">{describeExpiry(ssh)}</p>
                    <button class="cx-btn cx-btn--secondary cx-btn--sm" type="button" disabled={sshSaving} onclick={() => updateSsh(false)}>Disable</button>
                </div>
            {:else}
                <div class="st-split">
                    <div class="cx-segmented" role="group" aria-label="Duration" style="margin-left: 0">
                        {#each SSH_DURATIONS as option (option.label)}
                            <button type="button" aria-pressed={sshHours === option.hours} onclick={() => (sshHours = option.hours)}>{option.label}</button>
                        {/each}
                    </div>
                    <button class="cx-btn cx-btn--primary cx-btn--sm" type="button" disabled={sshSaving} aria-busy={sshSaving} onclick={() => updateSsh(true)}>Enable SSH access</button>
                </div>
            {/if}
        </SettingsSection>
        <SshApprovals onerror={(message) => (error = message)} />
    {/if}
</SettingsPage>
