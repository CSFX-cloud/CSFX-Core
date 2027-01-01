<script lang="ts">
    import { Ellipsis } from "@lucide/svelte";
    import { AnchoredMenu } from "$lib/components/design-system/anchored-menu.svelte";
    import type { MenuAction } from "$lib/components/resource-group/menu-action";

    let { label, actions }: { label: string; actions: MenuAction[] } = $props();

    const menu = new AnchoredMenu();

    function select(action: MenuAction) {
        menu.close();
        action.onselect();
    }
</script>

<svelte:window onclick={menu.closeOnOutside} onkeydown={menu.closeOnKey} onscroll={menu.close} onresize={menu.close} />

<button class="cx-icon-btn cx-icon-btn--sm rs-more" type="button" aria-label={label} aria-haspopup="menu" aria-expanded={menu.open} bind:this={menu.trigger} onclick={menu.toggle}>
    <Ellipsis class="cx-i" aria-hidden="true" />
</button>

{#if menu.open}
    <div class="am-menu" role="menu" aria-label={label} bind:this={menu.panel} style="top: {menu.position.top}px; right: {menu.position.right}px">
        {#each actions as action (action.label)}
            <button class="am-item {action.danger ? 'am-item--danger' : ''}" type="button" role="menuitem" disabled={action.disabled} onclick={() => select(action)}>
                <action.icon class="cx-i" aria-hidden="true" />{action.label}
            </button>
        {/each}
    </div>
{/if}
