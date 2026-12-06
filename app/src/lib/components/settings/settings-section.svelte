<script lang="ts">
    import type { Snippet } from "svelte";

    type Props = { id: string; title: string; description?: string; actions?: Snippet; flush?: boolean; children: Snippet };

    let { id, title, description, actions, flush = false, children }: Props = $props();
</script>

<section class="cx-section" aria-labelledby={id}>
    <div class="cx-section__head">
        <div>
            <h2 {id}>{title}</h2>
            {#if description}<p>{description}</p>{/if}
        </div>
        {#if actions}<div class="db-actions">{@render actions()}</div>{/if}
    </div>
    {#if flush}
        {@render children()}
    {:else}
        <div class="cx-surface st-surface">{@render children()}</div>
    {/if}
</section>
