<script lang="ts">
    import { X } from "@lucide/svelte";
    import type { Snippet } from "svelte";

    type Props = { count: number; onclear: () => void; children: Snippet };

    let { count, onclear, children }: Props = $props();
</script>

<div class="cx-bulk-bar" role="toolbar" aria-label="Bulk actions">
    <b>{count} selected</b>
    {@render children()}
    <button class="cx-icon-btn cx-icon-btn--sm cx-bulk-bar__clear" type="button" aria-label="Clear selection" onclick={onclear}>
        <X class="cx-i" aria-hidden="true" />
    </button>
</div>
