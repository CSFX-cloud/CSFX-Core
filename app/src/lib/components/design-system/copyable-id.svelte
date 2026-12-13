<script lang="ts">
    import { Check, Copy } from "@lucide/svelte";
    import { createClipboard } from "$lib/utils/clipboard.svelte";

    const SHORT_ID_LENGTH = 8;

    let { id, short = false, label = "Copy ID" }: { id: string; short?: boolean; label?: string } = $props();

    const clipboard = createClipboard();
</script>

<span class="cx-copy-id">
    {short ? id.slice(0, SHORT_ID_LENGTH) : id}
    <button class="cx-copy-id__btn" type="button" aria-label={label} onclick={() => clipboard.copy(id, "id")}>
        {#if clipboard.copiedKey === "id"}<Check class="cx-i" aria-hidden="true" />{:else}<Copy class="cx-i" aria-hidden="true" />{/if}
    </button>
</span>
