<script lang="ts">
    import { NumberInput } from "$lib/components/ui/number-input";
    import { onMount } from "svelte";
    import SettingsPage from "$lib/components/settings/settings-page.svelte";
    import SettingsSection from "$lib/components/settings/settings-section.svelte";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import { getLogsRetention, updateLogsRetention } from "$lib/api/logs";

    const MIN_RETENTION_DAYS = 1;
    const MAX_RETENTION_DAYS = 365;

    let retentionDays = $state<number | null>(null);
    let inputValue = $state("");
    let loading = $state(true);
    let saving = $state(false);
    let error = $state<string | null>(null);
    let saved = $state(false);

    async function load() {
        loading = true;
        try {
            const response = await getLogsRetention();
            retentionDays = response.retention_days;
            inputValue = String(response.retention_days);
            error = null;
        } catch (e) {
            error = e instanceof Error ? e.message : "failed to load retention setting";
        } finally {
            loading = false;
        }
    }

    async function save() {
        const days = Number(inputValue);
        if (!Number.isInteger(days) || days < MIN_RETENTION_DAYS || days > MAX_RETENTION_DAYS) {
            error = `retention days must be between ${MIN_RETENTION_DAYS} and ${MAX_RETENTION_DAYS}`;
            return;
        }
        saving = true;
        saved = false;
        try {
            const response = await updateLogsRetention(days);
            retentionDays = response.retention_days;
            error = null;
            saved = true;
        } catch (e) {
            error = e instanceof Error ? e.message : "failed to save retention setting";
        } finally {
            saving = false;
        }
    }

    onMount(load);
</script>

<SettingsPage title="Logs" description="How long events are kept on this cluster." {error}>
    <SettingsSection id="st-retention" title="Log retention" description="Logs older than this many days are deleted automatically every hour.">
        {#if loading}
            <div class="db-skeleton db-skeleton--row" style="width: 200px" aria-hidden="true"></div>
        {:else}
            <form
                class="cx-field"
                style="max-width: 280px"
                onsubmit={(event) => {
                    event.preventDefault();
                    save();
                }}
            >
                <label class="cx-label" for="retention-input">Retention (days)</label>
                <div class="st-row st-row--fit">
                    <NumberInput class="cx-input" id="retention-input" min={MIN_RETENTION_DAYS} max={MAX_RETENTION_DAYS} bind:value={inputValue} />
                    <button class="cx-btn cx-btn--secondary cx-btn--sm" type="submit" disabled={saving || inputValue === String(retentionDays)} aria-busy={saving}>
                        {saving ? "Saving" : "Save"}
                    </button>
                </div>
                {#if saved && !saving}<StatusIndicator tone="success" label="Saved" />{/if}
            </form>
        {/if}
    </SettingsSection>
</SettingsPage>
