<script lang="ts">
    import type { Component, Snippet } from "svelte";

    type Props = { icon: Component; title: string; description: string; children?: Snippet };

    let { icon: Icon, title, description, children }: Props = $props();
</script>

<section class="cx-empty" aria-label={title}>
    <span class="cx-empty__icon" aria-hidden="true"><Icon class="cx-i" /></span>
    <h2>{title}</h2>
    <p>{description}</p>
    {#if children}<div class="cx-empty__actions">{@render children()}</div>{/if}
</section>
