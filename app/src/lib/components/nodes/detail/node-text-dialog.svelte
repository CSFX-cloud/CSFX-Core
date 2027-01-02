<script lang="ts">
    import FormDrawer from "$lib/components/design-system/form-drawer.svelte";

    type Props = {
        title: string;
        subtitle: string;
        label: string;
        hint: string;
        pattern: RegExp;
        current: string;
        busy: boolean;
        error: string | null;
        onsubmit: (value: string) => void;
    };

    let { title, subtitle, label, hint, pattern, current, busy, error, onsubmit }: Props = $props();

    const uid = $props.id();

    let dialog = $state<FormDrawer | null>(null);
    let value = $state("");

    const trimmed = $derived(value.trim());
    const valid = $derived(pattern.test(trimmed) && trimmed !== current);

    export function open() {
        value = current;
        dialog?.open();
    }

    export function close() {
        dialog?.close();
    }
</script>

<FormDrawer bind:this={dialog} {title} {subtitle}>
    {#snippet footer()}
        <button class="cx-btn cx-btn--ghost cx-btn--sm" type="button" onclick={close}>Cancel</button>
        <button class="cx-btn cx-btn--primary cx-btn--sm" type="submit" form="{uid}-form" disabled={!valid || busy} aria-busy={busy}>
            {busy ? "Saving" : "Save"}
        </button>
    {/snippet}

    <form
        id="{uid}-form"
        class="md__fields"
        onsubmit={(event) => {
            event.preventDefault();
            if (valid) onsubmit(trimmed);
        }}
    >
        <div class="cx-field">
            <label class="cx-label" for="{uid}-value">{label}</label>
            <input class="cx-input" id="{uid}-value" type="text" maxlength="63" autocomplete="off" aria-invalid={trimmed !== "" && !pattern.test(trimmed)} bind:value />
            <p class="cx-hint">{hint}</p>
        </div>
        {#if error}<p class="cx-hint cx-hint--error">{error}</p>{/if}
    </form>
</FormDrawer>
