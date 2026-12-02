<script lang="ts">
    import { page } from "$app/state";
    import { breadcrumb } from "$lib/components/shell/breadcrumb.svelte";
    import { findSection } from "$lib/components/shell/navigation";

    const section = $derived(findSection(page.url.pathname));
</script>

<nav class="pc" aria-label="Breadcrumb">
    {#if breadcrumb.detail}
        <a class="db-crumb__link" href={section.href}>{section.title}</a>
        <span class="db-crumb__separator">/</span>
        <span class="db-crumb__current">{breadcrumb.detail}</span>
    {:else}
        <span class="db-crumb__current">{section.title}</span>
    {/if}
</nav>
