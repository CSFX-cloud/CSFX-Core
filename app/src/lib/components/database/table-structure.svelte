<script lang="ts">
    import type { DatabaseSchema, DatabaseTable } from "$lib/api/databases";
    import { formatBytes } from "$lib/utils/format";

    let { schema, table }: { schema: DatabaseSchema; table: DatabaseTable } = $props();

    const relations = $derived(schema.relations.filter((relation) => relation.source === table.id || relation.target === table.id));

    const nameOf = (id: number) => {
        const found = schema.tables.find((item) => item.id === id);
        return found ? `${found.schema}.${found.name}` : "unknown";
    };
</script>

<div class="dbs-structure">
    <section class="cx-section" aria-labelledby="table-columns">
        <div class="cx-section__head"><h2 id="table-columns">Columns</h2></div>
        <div class="db-scroll">
            <table class="cx-table cx-data-table">
                <thead><tr><th>Column</th><th>Type</th><th>Nullable</th><th>Default</th></tr></thead>
                <tbody>
                    {#each table.columns as column (column.name)}
                        <tr>
                            <td class="cx-mono">{column.name}{column.primary_key ? " (primary key)" : ""}</td>
                            <td class="cx-mono">{column.type}</td>
                            <td>{column.nullable ? "Yes" : "No"}</td>
                            <td class="cx-mono">{column.default_value ?? "-"}</td>
                        </tr>
                    {/each}
                </tbody>
            </table>
        </div>
    </section>
    {#if relations.length > 0}
        <section class="cx-section" aria-labelledby="table-relations">
            <div class="cx-section__head"><h2 id="table-relations">Dependencies</h2></div>
            <div class="db-scroll">
                <table class="cx-table cx-data-table">
                    <thead><tr><th>Foreign key</th><th>From</th><th>To</th></tr></thead>
                    <tbody>
                        {#each relations as relation (relation.id)}
                            <tr>
                                <td class="cx-mono">{relation.name}</td>
                                <td class="cx-mono">{nameOf(relation.source)} ({relation.source_columns.join(", ")})</td>
                                <td class="cx-mono">{nameOf(relation.target)} ({relation.target_columns.join(", ")})</td>
                            </tr>
                        {/each}
                    </tbody>
                </table>
            </div>
        </section>
    {/if}
    {#if table.indexes.length > 0}
        <section class="cx-section" aria-labelledby="table-indexes">
            <div class="cx-section__head"><h2 id="table-indexes">Indexes</h2></div>
            <div class="db-scroll">
                <table class="cx-table cx-data-table">
                    <thead><tr><th>Index</th><th>Size</th><th>Definition</th></tr></thead>
                    <tbody>
                        {#each table.indexes as index (index.name)}
                            <tr><td class="cx-mono">{index.name}</td><td>{formatBytes(index.bytes)}</td><td class="cx-mono dbs-wrap">{index.definition}</td></tr>
                        {/each}
                    </tbody>
                </table>
            </div>
        </section>
    {/if}
</div>
