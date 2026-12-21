<script lang="ts">
    import FormDrawer from "$lib/components/design-system/form-drawer.svelte";

    const NAME_PATTERN = /^[A-Za-z0-9]([A-Za-z0-9-]{0,61}[A-Za-z0-9])?$/;

    type Props = { current: string; busy: boolean; error: string | null; onsubmit: (name: string) => void };

    let { current, busy, error, onsubmit }: Props = $props();

    let dialog = $state<FormDrawer | null>(null);
    let name = $state("");

    const trimmed = $derived(name.trim());
    const valid = $derived(NAME_PATTERN.test(trimmed) && trimmed !== current);

    export function open() {
        name = current;
        dialog?.open();
    }

    export function close() {
        dialog?.close();
    }
</script>

<FormDrawer bind:this={dialog} title="Rename node" subtitle="The name is shown in the dashboard. The hostname of the machine stays unchanged.">
    {#snippet footer()}
        <button class="cx-btn cx-btn--ghost cx-btn--sm" type="button" onclick={close}>Cancel</button>
        <button class="cx-btn cx-btn--primary cx-btn--sm" type="submit" form="rename-form" disabled={!valid || busy} aria-busy={busy}>
            {busy ? "Saving" : "Save"}
        </button>
    {/snippet}

    <form
        id="rename-form"
        class="md__fields"
        onsubmit={(event) => {
            event.preventDefault();
            if (valid) onsubmit(trimmed);
        }}
    >
        <div class="cx-field">
            <label class="cx-label" for="node-name">Name</label>
            <input class="cx-input" id="node-name" type="text" maxlength="63" autocomplete="off" aria-invalid={trimmed !== "" && !NAME_PATTERN.test(trimmed)} bind:value={name} />
            <p class="cx-hint">Letters, digits and hyphens, up to 63 characters.</p>
        </div>
        {#if error}<p class="cx-hint cx-hint--error">{error}</p>{/if}
    </form>
</FormDrawer>
