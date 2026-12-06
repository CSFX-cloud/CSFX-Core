<script lang="ts" generics="T extends { id: string; name: string; href: string }">
    import type { Snippet } from "svelte";
    import { ChevronDown } from "@lucide/svelte";
    import { goto } from "$app/navigation";
    import { AnchoredMenu } from "$lib/components/design-system/anchored-menu.svelte";

    type Props = {
        label: string;
        kind: string;
        current: string;
        items: T[];
        currentId: string | null;
        allHref: string;
        allLabel: string;
        icon: Snippet<[T]>;
    };

    let { label, kind, current, items, currentId, allHref, allLabel, icon }: Props = $props();

    const menu = new AnchoredMenu();

    function select(href: string) {
        menu.close();
        goto(href);
    }
</script>

<svelte:window onclick={menu.closeOnOutside} onkeydown={menu.closeOnKey} onscroll={menu.close} onresize={menu.close} />

<button class="ctx-sw" type="button" aria-haspopup="menu" aria-expanded={menu.open} bind:this={menu.trigger} onclick={menu.toggle}>
    {current}<small>{kind}</small>
    <ChevronDown class="cx-i" aria-hidden="true" />
</button>

{#if menu.open}
    <div class="am-menu ctx-menu" role="menu" aria-label={label} style="top: {menu.position.top}px; left: {menu.position.left}px">
        {#each items as item (item.id)}
            <button class="am-item" type="button" role="menuitem" aria-current={item.id === currentId ? "true" : undefined} onclick={() => select(item.href)}>
                {@render icon(item)}
                <span class="ctx-menu__name">{item.name}</span>
            </button>
        {/each}
        <button class="am-item ctx-menu__all" type="button" role="menuitem" onclick={() => select(allHref)}>{allLabel}</button>
    </div>
{/if}
