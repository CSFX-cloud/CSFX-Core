<script module lang="ts">
    export type SummaryItem = { label: string; value: string | number; detail: string; mono?: boolean };
</script>

<script lang="ts">
    let { items, label = "Summary" }: { items: SummaryItem[]; label?: string } = $props();
</script>

<dl class="cx-summary" aria-label={label}>
    {#each items as item (item.label)}
        <div>
            <dt>{item.label}</dt>
            <dd>{#if item.mono}<span class="cx-summary__mono">{item.value}</span>{:else}{item.value}{/if} <small>{item.detail}</small></dd>
        </div>
    {/each}
</dl>
