<script lang="ts">
    import { RefreshCw } from "@lucide/svelte";
    import { auth } from "$lib/auth/store.svelte";
    import { listInvocations, type FunctionInvocation } from "$lib/api/functions";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import { formatUtc } from "$lib/utils/format";
    import { formatMilliseconds, INVOCATION_SOURCES, responseTone } from "$lib/utils/functions";
    import OutputBlock from "./output-block.svelte";

    const PAGE_SIZE = 50;
    const COLUMNS = 6;

    let { rgId, functionId }: { rgId: string; functionId: string } = $props();

    let rows = $state<FunctionInvocation[]>([]);
    let failedOnly = $state(false);
    let more = $state(false);
    let loading = $state(true);
    let openId = $state<string | null>(null);
    let error = $state<string | null>(null);

    async function load(failed: boolean, before?: string) {
        loading = true;
        try {
            const page = await listInvocations(rgId, functionId, { limit: PAGE_SIZE, before, failed: failed || undefined });
            if (failed !== failedOnly) return;
            rows = before ? [...rows, ...page] : page;
            more = page.length === PAGE_SIZE;
            error = null;
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to load invocations";
        } finally {
            loading = false;
        }
    }

    $effect(() => {
        if (auth.user) load(failedOnly);
    });
</script>

<div class="cx-sections">
    <div class="cx-toolbar">
        <label class="cx-check"><input type="checkbox" bind:checked={failedOnly} /> Failed only</label>
        <button class="cx-icon-btn cx-toolbar__icon" type="button" disabled={loading} aria-label="Refresh" title="Refresh" onclick={() => load(failedOnly)}><RefreshCw class="cx-i" aria-hidden="true" /></button>
    </div>
    {#if error}<p class="cx-hint cx-hint--error" role="alert">{error}</p>{/if}
    <div class="cx-table-frame">
        <table class="cx-table cx-data-table">
            <thead><tr><th>Time (UTC)</th><th>Result</th><th>Request</th><th>Trigger</th><th>Duration</th><th>Start</th></tr></thead>
            <tbody>
                {#each rows as row (row.id)}
                    <tr>
                        <td>
                            <button class="rs-link" type="button" aria-expanded={openId === row.id} onclick={() => (openId = openId === row.id ? null : row.id)}>
                                {formatUtc(row.started_at)}
                            </button>
                        </td>
                        <td><StatusIndicator tone={responseTone(row.status_code)} label={String(row.status_code)} /></td>
                        <td><code>{row.method} {row.path}</code></td>
                        <td class="cx-soft">{INVOCATION_SOURCES[row.source]}</td>
                        <td class="cx-num">{formatMilliseconds(row.duration_ms)}</td>
                        <td class="cx-soft">{row.cold_start ? "cold" : "warm"}</td>
                    </tr>
                    {#if openId === row.id}
                        <tr>
                            <td colspan={COLUMNS}>
                                {#if row.error}<p class="cx-hint cx-hint--error">{row.error}</p>{/if}
                                <OutputBlock label="Log output" text={row.log || "No log output"} />
                            </td>
                        </tr>
                    {/if}
                {:else}
                    <tr><td colspan={COLUMNS} class="cx-soft">{loading ? "Loading" : failedOnly ? "No failed calls." : "The function was not called yet."}</td></tr>
                {/each}
            </tbody>
        </table>
        {#if more}
            <div class="cx-pager">
                <span>{rows.length} calls</span>
                <div class="cx-pager__controls"><button type="button" disabled={loading} onclick={() => load(failedOnly, rows.at(-1)?.started_at)}>Load older calls</button></div>
            </div>
        {/if}
    </div>
</div>
