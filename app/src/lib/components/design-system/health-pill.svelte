<script lang="ts">
    import { ChevronRight } from "@lucide/svelte";
    import type { Tone } from "$lib/utils/dashboard";
    import StatusIndicator from "./status-indicator.svelte";

    type Props = { items: { name: string; tone: Tone | "" }[]; pressed?: boolean; onclick?: () => void };

    const NAMED = 2;

    let { items, pressed = false, onclick }: Props = $props();

    const ordered = $derived(items.toSorted((a, b) => Number(b.tone === "danger") - Number(a.tone === "danger")));
    const tone = $derived(ordered[0]?.tone === "danger" ? "danger" : "warning");
    const names = $derived(ordered.slice(0, NAMED).map((item) => item.name).join(", "));
</script>

{#if items.length === 0}
    <span class="cx-health-pill cx-health-pill--success"><StatusIndicator tone="success" label="Nothing needs attention" /></span>
{:else}
    <button class="cx-health-pill cx-health-pill--{tone}" type="button" aria-pressed={pressed} title="Show only what needs attention" {onclick}>
        <StatusIndicator {tone} label="Needs attention" />
        <b>{names}</b>
        {#if items.length > NAMED}<span class="cx-health-pill__more">+{items.length - NAMED} more</span>{/if}
        <ChevronRight class="cx-i cx-health-pill__chevron" aria-hidden="true" />
    </button>
{/if}
