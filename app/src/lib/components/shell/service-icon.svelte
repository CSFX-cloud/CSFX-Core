<script lang="ts">
    import Icon from "@iconify/svelte";
    import { serviceIcon } from "$lib/components/shell/service-icons";

    const BRAND_SIZES = { sm: 14, md: 18, lg: 22, xl: 28 };

    type Props = { name: string; size?: "sm" | "md" | "lg" | "xl"; brand?: string | null; plain?: boolean };

    let { name, size = "md", brand = null, plain = false }: Props = $props();

    const icon = $derived(serviceIcon(name));
</script>

<span class={plain ? "svc-glyph" : `svc-tile ${size === "md" ? "" : `svc-tile--${size}`}`} style={plain ? undefined : `background: ${icon.tile}`} aria-hidden="true">
    {#if brand}
        <Icon icon={brand} width={BRAND_SIZES[size]} height={BRAND_SIZES[size]} />
    {:else}
        <svg class="cx-i" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round">
            {@html icon.svg}
        </svg>
    {/if}
</span>
