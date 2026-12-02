<script module lang="ts">
    export type PageTab = { href: string; label: string; count?: number };
</script>

<script lang="ts">
    let { tabs, pathname, label = "Sections" }: { tabs: PageTab[]; pathname: string; label?: string } = $props();

    const current = $derived(tabs.filter((tab) => pathname.startsWith(tab.href)).sort((a, b) => b.href.length - a.href.length)[0]);
</script>

<nav class="cx-page-tabs" aria-label={label}>
    {#each tabs as tab (tab.href)}
        <a href={tab.href} aria-current={tab === current ? "page" : undefined}>{tab.label}{#if tab.count !== undefined} <small>{tab.count}</small>{/if}</a>
    {/each}
</nav>
