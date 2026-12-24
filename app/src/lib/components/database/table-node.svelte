<script lang="ts">
    import { Handle, Position, type NodeProps } from "@xyflow/svelte";
    import { KeyRound, Link } from "@lucide/svelte";
    import type { DatabaseTable } from "$lib/api/databases";
    import { MAX_GRAPH_COLUMNS } from "$lib/utils/schema-layout";

    let { data, selected }: NodeProps = $props();

    const table = $derived(data.table as DatabaseTable);
    const foreignKeys = $derived(data.foreignKeys as string[]);
    const hidden = $derived(table.columns.length - MAX_GRAPH_COLUMNS);
</script>

<Handle type="target" position={Position.Left} />
<div class="dbs-table" class:is-selected={selected}>
    <div class="dbs-table__name">{table.schema === "public" ? "" : `${table.schema}.`}{table.name}</div>
    <ul>
        {#each table.columns.slice(0, MAX_GRAPH_COLUMNS) as column (column.name)}
            <li>
                <span class="dbs-table__key">
                    {#if column.primary_key}<KeyRound aria-label="Primary key" />{:else if foreignKeys.includes(column.name)}<Link aria-label="Foreign key" />{/if}
                </span>
                <span class="dbs-table__column">{column.name}</span>
                <span class="dbs-table__type">{column.type}</span>
            </li>
        {/each}
        {#if hidden > 0}<li class="dbs-table__more">{hidden} more</li>{/if}
    </ul>
</div>
<Handle type="source" position={Position.Right} />
