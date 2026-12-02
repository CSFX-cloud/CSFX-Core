<script lang="ts">
    import { Check, Minus } from "@lucide/svelte";

    type Props = { checked: boolean | "mixed"; label: string; ontoggle?: () => void; header?: boolean };

    let { checked, label, ontoggle, header = false }: Props = $props();
</script>

<svelte:element this={header ? "th" : "td"} class="cx-data-table__select">
    {#if ontoggle}
        <button class="cx-checkbox" type="button" role="checkbox" aria-checked={checked} aria-label={label} onclick={ontoggle}>
            {#if checked === "mixed"}<Minus aria-hidden="true" />{:else if checked}<Check aria-hidden="true" />{/if}
        </button>
    {/if}
</svelte:element>
