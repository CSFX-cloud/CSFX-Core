<script lang="ts">
    import { KeyRound, Link } from "@lucide/svelte";

    type Column = { name: string; type: string; key?: "primary" | "foreign" };
    type Props = { columns: Column[]; rows: (string | null)[][]; label: string; firstRow?: number };

    const NUMERIC = /^(smallint|integer|bigint|numeric|real|double precision|money)/;

    let { columns, rows, label, firstRow = 1 }: Props = $props();
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
<div class="dbs-grid" role="region" aria-label={label} tabindex="0">
    <table>
        <thead>
            <tr>
                <th class="dbs-grid__number"><span class="db-sr-only">Row</span></th>
                {#each columns as column, index (index)}
                    <th>
                        <span>
                            {#if column.key === "primary"}<KeyRound aria-label="Primary key" />{:else if column.key === "foreign"}<Link aria-label="Foreign key" />{/if}
                            {column.name}
                            <small>{column.type}</small>
                        </span>
                    </th>
                {/each}
                <th class="dbs-grid__rest"></th>
            </tr>
        </thead>
        <tbody>
            {#each rows as cells, row (row)}
                <tr>
                    <td class="dbs-grid__number">{firstRow + row}</td>
                    {#each cells as cell, index (index)}
                        <td class:is-number={NUMERIC.test(columns[index].type)} class:is-null={cell === null} title={cell ?? undefined}>{cell ?? "NULL"}</td>
                    {/each}
                    <td class="dbs-grid__rest"></td>
                </tr>
            {/each}
        </tbody>
    </table>
    {#if rows.length === 0}<p class="dbs-grid__empty">No rows</p>{/if}
</div>
