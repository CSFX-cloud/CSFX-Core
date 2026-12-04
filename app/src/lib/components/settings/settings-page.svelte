<script lang="ts">
    import type { Snippet } from "svelte";
    import ErrorState from "$lib/components/design-system/error-state.svelte";

    type Props = { title: string; description: string; error?: string | null; actions?: Snippet; children: Snippet };

    let { title, description, error = null, actions, children }: Props = $props();
</script>

<div class="st-wrap">
    <div class="st-head">
        <div>
            <h2>{title}</h2>
            <p>{description}</p>
        </div>
        {#if actions}<div class="db-actions">{@render actions()}</div>{/if}
    </div>
    {#if error}<ErrorState title="Something went wrong" message={error} />{/if}
    {@render children()}
</div>
