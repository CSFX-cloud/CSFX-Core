<script module lang="ts">
    export type SummaryItem = { label: string; value: string | number; detail: string; mono?: boolean; usage?: number | null };
</script>

<script lang="ts">
    let { items, label = "Summary" }: { items: SummaryItem[]; label?: string } = $props();
</script>

<dl class="cx-summary" aria-label={label} style="--cx-cols: {items.length}">
    {#each items as item (item.label)}
        <div>
            <dt>{item.label}</dt>
            <dd>{#if item.mono}<span class="cx-summary__mono">{item.value}</span>{:else}{item.value}{/if} <small>{item.detail}</small></dd>
            {#if item.usage != null}
                <span class="cx-summary__bar" role="meter" aria-label="{item.label} usage" aria-valuemin="0" aria-valuemax="100" aria-valuenow={Math.round(item.usage * 100)}>
                    <span style="width: {Math.min(1, item.usage) * 100}%"></span>
                </span>
            {/if}
        </div>
    {/each}
</dl>
