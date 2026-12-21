<script lang="ts">
    import { createSecret, getVaultSettings, updateSecret, type SecretInput, type SecretSummary } from "$lib/api/vaults";
    import { getLocalTimeZone, today } from "@internationalized/date";
    import { DateInput } from "$lib/components/ui/date-input";
    import FormDrawer from "$lib/components/design-system/form-drawer.svelte";

    let { rgId, vaultId, onSaved }: { rgId: string; vaultId: string; onSaved: () => Promise<void> } = $props();

    const minimumDate = today(getLocalTimeZone()).toString();

    let dialog = $state<FormDrawer | null>(null);
    let existing = $state<SecretSummary | null>(null);
    let name = $state("");
    let value = $state("");
    let expiresAt = $state("");
    let saving = $state(false);
    let error = $state<string | null>(null);
    let namePattern = $state<string | null>(null);

    export function open(secret: SecretSummary | null) {
        getVaultSettings()
            .then((settings) => (namePattern = settings.secret_name_pattern))
            .catch(() => (namePattern = null));
        existing = secret;
        name = secret?.name ?? "";
        value = "";
        expiresAt = secret?.expires_at ?? "";
        dialog?.open();
    }

    function payload(): SecretInput {
        return { value, expires_at: expiresAt || null };
    }

    async function submit() {
        if (!value) return;
        saving = true;
        error = null;
        try {
            if (existing) await updateSecret(rgId, vaultId, existing.name, payload());
            else await createSecret(rgId, vaultId, { ...payload(), name: name.trim() });
            dialog?.close();
            await onSaved();
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to save secret";
        } finally {
            saving = false;
        }
    }
</script>

<FormDrawer bind:this={dialog} title={existing ? `New version of ${existing.name}` : "New secret"} onclose={() => (error = null)}>
    {#snippet footer()}
        <button class="cx-btn cx-btn--ghost cx-btn--sm" type="button" onclick={() => dialog?.close()}>Cancel</button>
        <button class="cx-btn cx-btn--primary cx-btn--sm" type="submit" form="secret-form" disabled={saving || !value || (!existing && !name.trim())} aria-busy={saving}>
            {saving ? "Saving" : "Save"}
        </button>
    {/snippet}

    <form
        id="secret-form"
        class="md__fields"
        onsubmit={(event) => {
            event.preventDefault();
            submit();
        }}
    >
        {#if !existing}
            <div class="cx-field">
                <label class="cx-label" for="secret-name">Name</label>
                <input class="cx-input" id="secret-name" placeholder="DATABASE_URL" autocomplete="off" bind:value={name} />
                {#if namePattern}<p class="cx-hint">Names must match <code>{namePattern}</code></p>{/if}
            </div>
        {/if}
        <div class="cx-field">
            <label class="cx-label" for="secret-value">Value</label>
            <input class="cx-input" id="secret-value" type="password" autocomplete="off" bind:value />
        </div>
        <div class="cx-field">
            <label class="cx-label" for="secret-expires">Expires</label>
            <DateInput id="secret-expires" min={minimumDate} bind:value={expiresAt} />
        </div>
        {#if error}<p class="cx-hint cx-hint--error">{error}</p>{/if}
    </form>
</FormDrawer>
