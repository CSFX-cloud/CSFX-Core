<script lang="ts">
    import { untrack } from "svelte";
    import { Play } from "@lucide/svelte";
    import { runDatabaseSql, type SqlResult } from "$lib/api/databases";
    import ResultGrid from "$lib/components/database/result-grid.svelte";
    import { highlightCode } from "$lib/utils/code-highlight";
    import { pluralize } from "$lib/utils/format";

    const EXAMPLE = "SELECT schemaname, relname, n_live_tup\nFROM pg_stat_user_tables\nORDER BY n_live_tup DESC;";

    let { groupId, databaseId, sql = $bindable() }: { groupId: string; databaseId: string; sql: string } = $props();

    let result = $state.raw<SqlResult | null>(null);
    let error = $state<string | null>(null);
    let running = $state(false);
    let selection = $state("");
    let gutter = $state<HTMLDivElement | null>(null);
    let textarea = $state<HTMLTextAreaElement | null>(null);
    let layer = $state<HTMLPreElement | null>(null);

    const highlighted = $derived(highlightCode(sql, "sql"));
    const lineCount = $derived(sql.split("\n").length);
    const statement = $derived(selection.trim() || sql.trim());

    if (untrack(() => sql) === "") sql = EXAMPLE;

    function syncScroll() {
        if (!textarea || !gutter || !layer) return;
        gutter.scrollTop = textarea.scrollTop;
        layer.scrollTop = textarea.scrollTop;
        layer.scrollLeft = textarea.scrollLeft;
    }

    function syncSelection() {
        if (textarea) selection = textarea.value.slice(textarea.selectionStart, textarea.selectionEnd);
    }

    async function run() {
        if (running || !statement) return;
        running = true;
        error = null;
        try {
            result = await runDatabaseSql(groupId, databaseId, statement);
        } catch (e) {
            result = null;
            error = e instanceof Error ? e.message : "Failed to run the statement";
        } finally {
            running = false;
        }
    }

    function onkeydown(event: KeyboardEvent) {
        if (event.key !== "Enter" || !(event.metaKey || event.ctrlKey)) return;
        event.preventDefault();
        run();
    }
</script>

<div class="dbs-frame dbs-sql">
    <div class="dbs-pane__bar">
        <h2>SQL editor</h2>
        <span>Runs with full rights on this database. Changes are saved at once.</span>
        <button class="cx-btn cx-btn--primary cx-btn--sm dbs-sql__run" type="button" disabled={running || !statement} aria-busy={running} title="Ctrl or Cmd and Enter" onclick={run}>
            <Play class="cx-i" aria-hidden="true" />
            {running ? "Running" : selection.trim() ? "Run selection" : "Run"}
        </button>
    </div>
    <div class="cp-code dbs-sql__code">
        <div class="cp-code__nums" bind:this={gutter} aria-hidden="true">
            {#each { length: lineCount } as _, index (index)}<div>{index + 1}</div>{/each}
        </div>
        <pre class="cp-code__layer" bind:this={layer}>{@html highlighted}</pre>
        <textarea class="cp-code__input" aria-label="SQL" spellcheck="false" autocapitalize="off" bind:this={textarea} onscroll={syncScroll} onselect={syncSelection} onkeyup={syncSelection} onpointerup={syncSelection} {onkeydown} bind:value={sql}></textarea>
    </div>
    <section class="dbs-pane" aria-label="Result" aria-live="polite">
        {#if error}
            <pre class="dbs-sql__error">{error}</pre>
        {:else if !result}
            <p class="dbs-pane__note cx-hint">Run a statement to see its result here.</p>
        {:else if result.columns.length > 0}
            <ResultGrid columns={result.columns} rows={result.rows} label="Query result" />
        {:else}
            <p class="dbs-pane__note cx-hint">{result.message ?? "Done"}</p>
        {/if}
        {#if result}
            <div class="dbs-pane__bar dbs-pane__bar--foot">
                <span>{pluralize(result.rows.length, "row")}, {result.duration_ms} ms</span>
                {#if result.truncated}<span>Only the first rows are shown. Add a LIMIT or a WHERE to narrow it down.</span>{/if}
            </div>
        {/if}
    </section>
</div>
