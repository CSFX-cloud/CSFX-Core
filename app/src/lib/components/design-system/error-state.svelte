<script lang="ts">
    import { CircleAlert, RefreshCw } from "@lucide/svelte";

    type Props = { message: string; title?: string; onretry?: () => void };

    let { message, title = "Could not load data", onretry }: Props = $props();
</script>

<div class="cx-error" role="alert">
    <CircleAlert class="cx-i" aria-hidden="true" />
    <div class="cx-error__text">
        <b>{title}</b>
        <p>{message}</p>
    </div>
    {#if onretry}
        <button class="cx-btn cx-btn--secondary cx-btn--sm" type="button" onclick={onretry}>
            <RefreshCw class="cx-i" aria-hidden="true" />Retry
        </button>
    {/if}
</div>
