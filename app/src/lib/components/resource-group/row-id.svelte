<script lang="ts">
    import { Check, Copy } from "@lucide/svelte";
    import { createClipboard } from "$lib/utils/clipboard.svelte";

    const SHORT_ID_LENGTH = 8;

    let { id }: { id: string } = $props();

    const clipboard = createClipboard();
</script>

<td>
    <span class="rg-id">
        {id.slice(0, SHORT_ID_LENGTH)}
        <button class="rg-copy" type="button" aria-label="Copy ID" onclick={() => clipboard.copy(id, "id")}>
            {#if clipboard.copiedKey === "id"}<Check class="cx-i" aria-hidden="true" />{:else}<Copy class="cx-i" aria-hidden="true" />{/if}
        </button>
    </span>
</td>
