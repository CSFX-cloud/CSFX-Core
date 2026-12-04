<script module lang="ts">
    export const ATTENTION_OPTION = { value: "attention", label: "Needs attention", tone: "warning" as const };

    export const statusOptions = (statuses: Iterable<string>) =>
        [...new Set(statuses)].sort().map((value) => ({ value, label: value.replaceAll("_", " "), status: value }));
</script>

<script lang="ts">
    import { Check, ChevronDown, Search } from "@lucide/svelte";
    import type { Component, Snippet } from "svelte";
    import type { Tone } from "$lib/utils/dashboard";
    import { AnchoredMenu } from "$lib/components/design-system/anchored-menu.svelte";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import ServiceIcon from "$lib/components/shell/service-icon.svelte";

    type Option = { value: string; label: string; icon?: Component; service?: string; status?: string; tone?: Tone | "" };
    type Props = {
        label: string;
        options: Option[];
        value?: string;
        values?: string[];
        allLabel?: string | null;
        block?: boolean;
        icon?: Component;
        optionIcon?: Snippet<[string]>;
    };

    let { label, options, value = $bindable(""), values = $bindable(), allLabel = "All", block = false, icon: LabelIcon, optionIcon }: Props = $props();

    const menu = new AnchoredMenu();
    let search = $state("");

    const multiple = $derived(values !== undefined);
    const baseEntries = $derived(multiple || allLabel === null ? options : [{ value: "", label: allLabel }, ...options]);
    const entries = $derived(baseEntries.filter((entry) => entry.label.toLowerCase().includes(search.trim().toLowerCase())));
    const active = $derived(multiple ? (values?.length ?? 0) > 0 : value !== "");
    const selectedLabel = $derived.by(() => {
        if (!multiple) return baseEntries.find((entry) => entry.value === value)?.label ?? allLabel ?? "";
        if (values?.length === 1) return options.find((option) => option.value === values?.[0])?.label ?? allLabel ?? "";
        return values?.length ? `${values.length} selected` : (allLabel ?? "");
    });
    const isChecked = (entry: string) => (multiple ? (values?.includes(entry) ?? false) : entry === value);

    $effect(() => {
        menu.keepOpenInside = multiple;
    });

    $effect(() => {
        if (!menu.open) search = "";
    });

    const focusOnMount = (node: HTMLElement) => node.focus();

    function select(next: string) {
        if (!multiple) {
            value = next;
            menu.close();
            return;
        }
        values = values?.includes(next) ? values.filter((current) => current !== next) : [...(values ?? []), next];
    }
</script>

<svelte:window onclick={menu.closeOnOutside} onkeydown={menu.closeOnKey} onscroll={menu.close} onresize={menu.close} />

<button class="cx-filter-select" class:cx-filter-select--block={block} type="button" data-active={active} aria-haspopup="menu" aria-expanded={menu.open} bind:this={menu.trigger} onclick={menu.toggle}>
    {#if LabelIcon}<LabelIcon class="cx-i cx-filter-select__icon" aria-hidden="true" />{/if}
    {label}<b>{selectedLabel}</b>
    <ChevronDown class="cx-i" aria-hidden="true" />
</button>

{#if menu.open}
    <div class="am-menu cx-filter-select__menu" role="menu" aria-label={label} bind:this={menu.panel} style="top: {menu.position.top}px; left: {menu.position.left}px">
        {#if multiple}
            <label class="cx-filter-select__search">
                <Search class="cx-i" aria-hidden="true" />
                <input type="search" placeholder="Search {label.toLowerCase()}" aria-label="Search {label}" bind:value={search} use:focusOnMount />
            </label>
        {/if}
        {#each entries as entry (entry.value)}
            <button class="am-item" type="button" role={multiple ? "menuitemcheckbox" : "menuitemradio"} aria-checked={isChecked(entry.value)} onclick={() => select(entry.value)}>
                <span class={multiple ? "cx-filter-select__box" : "cx-filter-select__tick"} data-checked={isChecked(entry.value)}>{#if isChecked(entry.value)}<Check class="cx-i" aria-hidden="true" />{/if}</span>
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
        {:else}
            <p class="cx-filter-select__empty">No matches</p>
        {/each}
    </div>
{/if}
