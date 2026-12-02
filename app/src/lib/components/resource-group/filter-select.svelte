<script lang="ts">
    import { Check, ChevronDown } from "@lucide/svelte";
    import type { Component } from "svelte";
    import ResourceStatus from "$lib/components/resource-group/resource-status.svelte";
    import ServiceIcon from "$lib/components/shell/service-icon.svelte";

    const MENU_GAP_PX = 4;

    type Option = { value: string; label: string; icon?: Component; service?: string; status?: string };
    type Props = { label: string; options: Option[]; value: string; allLabel?: string };

    let { label, options, value = $bindable(), allLabel = "All" }: Props = $props();

    let open = $state(false);
    let trigger = $state<HTMLButtonElement>();
    let position = $state({ top: 0, left: 0 });

    const entries = $derived([{ value: "", label: allLabel }, ...options]);
    const selectedLabel = $derived(entries.find((entry) => entry.value === value)?.label ?? allLabel);

    function toggle() {
        if (open) {
            open = false;
            return;
        }
        const bounds = trigger?.getBoundingClientRect();
        if (bounds) position = { top: bounds.bottom + MENU_GAP_PX, left: bounds.left };
        open = true;
    }

    function select(next: string) {
        value = next;
        open = false;
    }

    function closeOnOutside(event: MouseEvent) {
        if (open && !trigger?.contains(event.target as Node)) open = false;
    }

    function closeOnKey(event: KeyboardEvent) {
        if (event.key === "Escape") open = false;
    }
</script>

<svelte:window onclick={closeOnOutside} onkeydown={closeOnKey} onscroll={() => (open = false)} onresize={() => (open = false)} />

<button class="rg-select" type="button" data-active={value !== ""} aria-haspopup="menu" aria-expanded={open} bind:this={trigger} onclick={toggle}>
    {label}<b>{selectedLabel}</b>
    <ChevronDown class="cx-i" aria-hidden="true" />
</button>

{#if open}
    <div class="am-menu rg-select__menu" role="menu" aria-label={label} style="top: {position.top}px; left: {position.left}px">
        {#each entries as entry (entry.value)}
            <button class="am-item" type="button" role="menuitemradio" aria-checked={entry.value === value} onclick={() => select(entry.value)}>
                <span class="rg-select__tick">{#if entry.value === value}<Check class="cx-i" aria-hidden="true" />{/if}</span>
                {#if "status" in entry && entry.status}
                    <ResourceStatus status={entry.status} />
                {:else}
                    {#if "service" in entry && entry.service}
                        <ServiceIcon plain name={entry.service} />
                    {:else if "icon" in entry && entry.icon}
                        <entry.icon class="cx-i" aria-hidden="true" />
                    {/if}
                    <span class="rg-select__name">{entry.label}</span>
                {/if}
            </button>
        {/each}
    </div>
{/if}
