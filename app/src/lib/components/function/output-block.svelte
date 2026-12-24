<script lang="ts">
    let { label, text }: { label: string; text: string } = $props();
</script>

<pre class="cx-mono" aria-label={label}>{text}</pre>

<style>
    pre {
        margin: 0;
        padding: var(--space-3) var(--space-4);
        max-height: 360px;
        overflow: auto;
        border: 1px solid var(--border-200);
        border-radius: 6px;
        background: var(--bg-inset);
        font-size: 12px;
        line-height: 18px;
        white-space: pre-wrap;
        overflow-wrap: anywhere;
    }
</style>
