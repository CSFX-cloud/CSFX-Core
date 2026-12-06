<script lang="ts">
    import { page } from "$app/state";
    import { breadcrumb } from "$lib/components/shell/breadcrumb.svelte";
    import { findNavItem, findNavSection, findSection } from "$lib/components/shell/navigation";

    const section = $derived(findSection(page.url.pathname));
    const navItem = $derived(findNavItem(page.url.pathname));
    const navSection = $derived(findNavSection(page.url.pathname));
    const parent = $derived(navItem && navSection.label !== navItem.title ? navSection.label : null);
</script>

{#if !breadcrumb.hidden}
    <nav class="pc" aria-label="Breadcrumb">
        {#if breadcrumb.detail}
            <a class="db-crumb__link" href={section.href}>{section.title}</a>
            <span class="db-crumb__separator">/</span>
            <span class="db-crumb__current">{breadcrumb.detail}</span>
        {:else if parent}
            <span class="db-crumb__link">{parent}</span>
            <span class="db-crumb__separator">/</span>
            <span class="db-crumb__current">{section.title}</span>
        {:else}
            <span class="db-crumb__current">{section.title}</span>
        {/if}
    </nav>
{/if}
