<script lang="ts">
    import { ChevronLeft, ChevronRight, Eye, RefreshCw, Search, Table2, Terminal } from "@lucide/svelte";
    import { getTableRows, type DatabaseSchema, type TableRows } from "$lib/api/databases";
    import ResultGrid from "$lib/components/database/result-grid.svelte";
    import TableStructure from "$lib/components/database/table-structure.svelte";
    import EmptyState from "$lib/components/design-system/empty-state.svelte";
    import { formatBytes, pluralize } from "$lib/utils/format";

    type Props = {
        groupId: string;
        databaseId: string;
        schema: DatabaseSchema;
        selectedId: number | null;
        onselect: (tableId: number) => void;
        onquery: (sql: string) => void;
    };

    const PAGE_SIZE = 100;

    let { groupId, databaseId, schema, selectedId, onselect, onquery }: Props = $props();

    let search = $state("");
    let view = $state<"data" | "structure">("data");
    let offset = $state(0);
    let refreshes = $state(0);
    let rows = $state.raw<TableRows | null>(null);
    let error = $state<string | null>(null);

    const matching = $derived(schema.tables.filter((item) => `${item.schema}.${item.name}`.toLowerCase().includes(search.trim().toLowerCase())));
    const table = $derived(schema.tables.find((item) => item.id === selectedId) ?? schema.tables[0] ?? null);
    const foreignKeys = $derived(new Set(schema.relations.filter((relation) => relation.source === table?.id).flatMap((relation) => relation.source_columns)));
    const columns = $derived(
        (rows?.columns ?? []).map((name) => {
            const column = table?.columns.find((item) => item.name === name);
            const key = column?.primary_key ? ("primary" as const) : foreignKeys.has(name) ? ("foreign" as const) : undefined;
            return { name, type: column?.type ?? "", key };
        }),
    );

    const quoted = (name: string) => `"${name.replaceAll('"', '""')}"`;

    function select(tableId: number) {
        offset = 0;
        onselect(tableId);
    }

    $effect(() => {
        const current = table;
        if (!current || refreshes < 0) return;
        let stale = false;
        error = null;
        getTableRows(groupId, databaseId, current, offset)
            .then((result) => {
                if (!stale) rows = result;
            })
            .catch((e) => {
                if (!stale) error = e instanceof Error ? e.message : "Failed to read the rows";
            });
        return () => {
            stale = true;
            rows = null;
        };
    });
</script>

{#if !table}
    <EmptyState icon={Table2} title="No tables yet." description="Create your first table in the SQL editor or connect with any PostgreSQL client." />
{:else}
    {#if schema.truncated}<p class="cx-hint">Only the first {schema.tables.length} tables are shown.</p>{/if}
    <div class="dbs-frame dbs-browser">
        <nav class="dbs-browser__list" aria-label="Tables">
            <label class="cx-search-field">
                <Search class="cx-i" aria-hidden="true" />
                <input type="search" placeholder="Search tables" aria-label="Search tables" bind:value={search} />
            </label>
            {#each matching as item (item.id)}
                <button type="button" aria-current={item.id === table.id ? "true" : undefined} onclick={() => select(item.id)}>
                    {#if item.is_view}<Eye aria-label="View" />{:else}<Table2 aria-hidden="true" />{/if}
                    <span>{item.schema === "public" ? "" : `${item.schema}.`}{item.name}</span>
                </button>
            {:else}
                <p class="cx-hint">No table matches.</p>
            {/each}
        </nav>
        <section class="dbs-pane" aria-labelledby="table-name">
            <header class="dbs-pane__bar">
                <h2 id="table-name">{table.schema}.{table.name}</h2>
                <div class="cx-segmented" role="group" aria-label="View">
                    <button type="button" aria-pressed={view === "data"} onclick={() => (view = "data")}>Data</button>
                    <button type="button" aria-pressed={view === "structure"} onclick={() => (view = "structure")}>Structure</button>
                </div>
                <button class="cx-icon-btn cx-icon-btn--sm" type="button" aria-label="Refresh rows" onclick={() => (refreshes += 1)}><RefreshCw class="cx-i" aria-hidden="true" /></button>
                <button class="cx-btn cx-btn--secondary cx-btn--sm" type="button" onclick={() => onquery(`SELECT *\nFROM ${quoted(table.schema)}.${quoted(table.name)}\nLIMIT 100;`)}>
                    <Terminal class="cx-i" aria-hidden="true" />
                    Open in SQL editor
                </button>
            </header>
            {#if view === "structure"}
                <TableStructure {schema} {table} />
            {:else if error}
                <p class="dbs-pane__note cx-hint cx-hint--error">{error}</p>
            {:else if !rows}
                <p class="dbs-pane__note cx-hint">Loading rows.</p>
            {:else}
                <ResultGrid {columns} rows={rows.rows} firstRow={offset + 1} label="Rows of {table.name}" />
            {/if}
            <footer class="dbs-pane__bar dbs-pane__bar--foot">
                <span>About {pluralize(table.estimated_rows, "row")}, {formatBytes(table.total_bytes)}</span>
                {#if view === "data" && rows?.rows.length}
                    <span>{offset + 1} to {offset + rows.rows.length}</span>
                {/if}
                {#if view === "data"}
                    <button class="cx-icon-btn cx-icon-btn--sm" type="button" aria-label="Previous rows" disabled={offset === 0} onclick={() => (offset -= PAGE_SIZE)}><ChevronLeft class="cx-i" aria-hidden="true" /></button>
                    <button class="cx-icon-btn cx-icon-btn--sm" type="button" aria-label="Next rows" disabled={!rows?.has_more} onclick={() => (offset += PAGE_SIZE)}><ChevronRight class="cx-i" aria-hidden="true" /></button>
                {/if}
            </footer>
        </section>
    </div>
{/if}
