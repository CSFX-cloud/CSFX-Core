<script lang="ts">
    import { onMount } from "svelte";
    import SettingsPage from "$lib/components/settings/settings-page.svelte";
    import SettingsSection from "$lib/components/settings/settings-section.svelte";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import { getVaultSettings, updateVaultSettings } from "$lib/api/vaults";

    const PRESETS = [
        { label: "Upper case with underscores", pattern: "[A-Z][A-Z0-9_]*" },
        { label: "Lower case with hyphens", pattern: "[a-z][a-z0-9-]*" },
    ];

    let storedPattern = $state("");
    let pattern = $state("");
    let loading = $state(true);
    let saving = $state(false);
    let saved = $state(false);
    let error = $state<string | null>(null);

    async function load() {
        try {
            const settings = await getVaultSettings();
            storedPattern = pattern = settings.secret_name_pattern ?? "";
        } catch (e) {
            error = e instanceof Error ? e.message : "failed to load vault settings";
        } finally {
            loading = false;
        }
    }

    async function save() {
        saving = true;
        saved = false;
        try {
            const settings = await updateVaultSettings({ secret_name_pattern: pattern.trim() || null });
            storedPattern = pattern = settings.secret_name_pattern ?? "";
            error = null;
            saved = true;
        } catch (e) {
            error = e instanceof Error ? e.message : "failed to save vault settings";
        } finally {
            saving = false;
        }
    }

    onMount(load);
</script>

<SettingsPage title="Vaults" description="Organization wide rules for key vaults." {error}>
    <SettingsSection id="st-secret-names" title="Secret naming rule" description="Secret names must match this regular expression in full. The API gateway rejects other names. Leave empty to allow any valid name.">
        {#if loading}
            <div class="db-skeleton db-skeleton--row" style="width: 280px" aria-hidden="true"></div>
        {:else}
            <form
                class="cx-field"
                style="max-width: 480px"
                onsubmit={(event) => {
                    event.preventDefault();
                    save();
                }}
            >
                <label class="cx-label" for="secret-name-pattern">Pattern</label>
                <div class="st-row">
                    <input class="cx-input" id="secret-name-pattern" placeholder="[A-Z][A-Z0-9_]*" autocomplete="off" spellcheck="false" bind:value={pattern} />
                    <button class="cx-btn cx-btn--secondary cx-btn--sm" type="submit" style="height: 44px" disabled={saving || pattern === storedPattern} aria-busy={saving}>
                        {saving ? "Saving" : "Save"}
                    </button>
                </div>
                <div class="st-row">
                    {#each PRESETS as preset (preset.pattern)}
                        <button class="cx-btn cx-btn--ghost cx-btn--sm" type="button" onclick={() => (pattern = preset.pattern)}>{preset.label}</button>
                    {/each}
                </div>
                {#if saved && !saving}<StatusIndicator tone="success" label="Saved" />{/if}
            </form>
        {/if}
    </SettingsSection>
</SettingsPage>
