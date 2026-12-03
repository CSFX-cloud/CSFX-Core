<script module lang="ts">
    export type PageTab = { href: string; label: string; count?: number };
    export type StateTab<T extends string = string> = { id: T; label: string; count?: number };
</script>

<script lang="ts" generics="T extends string">
    type Props =
        | { tabs: PageTab[]; pathname: string; label?: string }
        | { tabs: StateTab<T>[]; active: T; onselect: (id: T) => void; label?: string };

    let props: Props = $props();

    const current = $derived(
        "pathname" in props
            ? props.tabs.filter((tab) => props.pathname.startsWith(tab.href)).sort((a, b) => b.href.length - a.href.length)[0]
            : undefined,
    );
</script>

<nav class="cx-page-tabs" aria-label={props.label ?? "Sections"}>
    {#if "pathname" in props}
        {#each props.tabs as tab (tab.href)}
            <a href={tab.href} aria-current={tab === current ? "page" : undefined}>{tab.label}{#if tab.count !== undefined} <small>{tab.count}</small>{/if}</a>
        {/each}
    {:else}
        {@const { tabs, active, onselect } = props}
        {#each tabs as tab (tab.id)}
            <button type="button" aria-current={tab.id === active ? "true" : undefined} onclick={() => onselect(tab.id)}>{tab.label}{#if tab.count !== undefined} <small>{tab.count}</small>{/if}</button>
        {/each}
    {/if}
</nav>
