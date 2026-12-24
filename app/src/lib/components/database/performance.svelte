<script lang="ts">
    import type { DatabaseInsights } from "$lib/api/databases";
    import SummaryStrip, { type SummaryItem } from "$lib/components/design-system/summary-strip.svelte";
    import { createClipboard } from "$lib/utils/clipboard.svelte";
    import { ADVICE, formatMilliseconds } from "$lib/utils/databases";
    import { formatBytes, formatPercent } from "$lib/utils/format";

    let { insights }: { insights: DatabaseInsights } = $props();

    const clipboard = createClipboard();
    const percent = (ratio: number | null) => formatPercent(ratio === null ? null : ratio * 100);

    const items = $derived<SummaryItem[]>([
        {
            label: "Connections",
            value: insights.activity.connections,
            detail: `of ${insights.activity.max_connections}`,
            usage: insights.activity.connections / insights.activity.max_connections,
        },
        { label: "Reads from memory", value: percent(insights.activity.cache_hit_ratio), detail: "99% or more is good" },
        { label: "Waiting for locks", value: insights.activity.waiting, detail: `${insights.activity.deadlocks} deadlocks so far` },
        { label: "Longest transaction", value: `${insights.activity.longest_transaction_seconds} s`, detail: "" },
        { label: "Temporary files", value: formatBytes(insights.activity.temp_bytes), detail: "written so far" },
    ]);
</script>

<div class="cx-sections">
    <SummaryStrip {items} label="Database activity" />
    <section class="cx-section" aria-labelledby="database-advice">
        <div class="cx-section__head">
            <div>
                <h2 id="database-advice">Suggestions</h2>
                <p>Nothing here is applied for you. Copy a statement and run it when it suits you.</p>
            </div>
        </div>
        {#if insights.advice.length === 0}
            <p class="cx-hint">Nothing to improve right now.</p>
        {:else}
            <div class="db-scroll">
                <table class="cx-table cx-data-table">
                    <thead><tr><th>Finding</th><th>Object</th><th>Statement</th><th></th></tr></thead>
                    <tbody>
                        {#each insights.advice as advice, index (index)}
                            <tr>
                                <td>{ADVICE[advice.kind].title}<p class="cx-hint">{ADVICE[advice.kind].reason}</p></td>
                                <td class="cx-mono">{advice.object}{#if advice.detail}<p class="cx-hint">{advice.detail}</p>{/if}</td>
                                <td class="cx-mono dbs-wrap">{advice.statement ?? "-"}</td>
                                <td>
                                    {#if advice.statement}
                                        {@const statement = advice.statement}
                                        <button class="cx-btn cx-btn--secondary cx-btn--sm" type="button" onclick={() => clipboard.copy(statement, String(index))}>
                                            {clipboard.copiedKey === String(index) ? "Copied" : "Copy"}
                                        </button>
                                    {/if}
                                </td>
                            </tr>
                        {/each}
                    </tbody>
                </table>
            </div>
        {/if}
    </section>
    <section class="cx-section" aria-labelledby="database-queries">
        <div class="cx-section__head">
            <div>
                <h2 id="database-queries">Queries that take the most time</h2>
                <p>Added up on the current leader since its statistics were last reset</p>
            </div>
        </div>
        {#if insights.queries.length === 0}
            <p class="cx-hint">No queries recorded yet.</p>
        {:else}
            <div class="db-scroll">
                <table class="cx-table cx-data-table">
                    <thead><tr><th>Query</th><th>Share</th><th>Calls</th><th>Average</th><th>Total</th><th>From memory</th></tr></thead>
                    <tbody>
                        {#each insights.queries as query (query.id)}
                            <tr>
                                <td class="cx-mono dbs-wrap">{query.query}</td>
                                <td>{percent(query.share)}</td>
                                <td>{query.calls.toLocaleString("en-US")}</td>
                                <td>{formatMilliseconds(query.mean_ms)}</td>
                                <td>{formatMilliseconds(query.total_ms)}</td>
                                <td>{percent(query.cache_hit_ratio)}</td>
                            </tr>
                        {/each}
                    </tbody>
                </table>
            </div>
        {/if}
    </section>
</div>
