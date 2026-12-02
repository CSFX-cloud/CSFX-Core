<script module lang="ts">
    export const ATTENTION_OPTION = { value: "attention", label: "Needs attention", tone: "warning" as const };

    export const statusOptions = (statuses: Iterable<string>) =>
        [...new Set(statuses)].sort().map((value) => ({ value, label: value.replaceAll("_", " "), status: value }));
</script>

<script lang="ts">
    import { Check, ChevronDown } from "@lucide/svelte";
    import type { Component, Snippet } from "svelte";
    import type { Tone } from "$lib/utils/dashboard";
    import { AnchoredMenu } from "$lib/components/design-system/anchored-menu.svelte";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import ServiceIcon from "$lib/components/shell/service-icon.svelte";

    type Option = { value: string; label: string; icon?: Component; service?: string; status?: string; tone?: Tone | "" };
    type Props = { label: string; options: Option[]; value: string; allLabel?: string; optionIcon?: Snippet<[string]> };

    let { label, options, value = $bindable(), allLabel = "All", optionIcon }: Props = $props();

    const menu = new AnchoredMenu();
    const entries = $derived([{ value: "", label: allLabel }, ...options]);
    const selectedLabel = $derived(entries.find((entry) => entry.value === value)?.label ?? allLabel);

    function select(next: string) {
        value = next;
        menu.close();
    }
</script>

<svelte:window onclick={menu.closeOnOutside} onkeydown={menu.closeOnKey} onscroll={menu.close} onresize={menu.close} />

<button class="cx-filter-select" type="button" data-active={value !== ""} aria-haspopup="menu" aria-expanded={menu.open} bind:this={menu.trigger} onclick={menu.toggle}>
    {label}<b>{selectedLabel}</b>
    <ChevronDown class="cx-i" aria-hidden="true" />
</button>

{#if menu.open}
    <div class="am-menu cx-filter-select__menu" role="menu" aria-label={label} style="top: {menu.position.top}px; left: {menu.position.left}px">
        {#each entries as entry (entry.value)}
            <button class="am-item" type="button" role="menuitemradio" aria-checked={entry.value === value} onclick={() => select(entry.value)}>
                <span class="cx-filter-select__tick">{#if entry.value === value}<Check class="cx-i" aria-hidden="true" />{/if}</span>
                {#if "status" in entry && entry.status}
                    <StatusIndicator status={entry.status} />
                {:else if "tone" in entry && entry.tone !== undefined}
                    <StatusIndicator tone={entry.tone} label={entry.label} />
                {:else}
                    {#if optionIcon && entry.value !== ""}
                        {@render optionIcon(entry.value)}
                    {:else if "service" in entry && entry.service}
                        <ServiceIcon plain name={entry.service} />
                    {:else if "icon" in entry && entry.icon}
                        <entry.icon class="cx-i" aria-hidden="true" />
                    {/if}
                    <span class="cx-filter-select__name">{entry.label}</span>
                {/if}
            </button>
        {/each}
    </div>
{/if}
