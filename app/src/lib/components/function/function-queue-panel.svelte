<script lang="ts">
    import { RefreshCw, RotateCcw, Trash2 } from "@lucide/svelte";
    import { auth } from "$lib/auth/store.svelte";
    import { deleteFunctionJob, listFunctionJobs, retryFunctionJob, type FunctionJob, type JobStatus } from "$lib/api/functions";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import { formatUtc } from "$lib/utils/format";
    import { INVOCATION_SOURCES } from "$lib/utils/functions";
    import type { Tone } from "$lib/utils/dashboard";

    const STATUS: Record<JobStatus, { tone: Tone; label: string }> = {
        queued: { tone: "warning", label: "Queued" },
        dead: { tone: "danger", label: "Failed" },
    };

    let { rgId, functionId }: { rgId: string; functionId: string } = $props();

    let jobs = $state<FunctionJob[]>([]);
    let busy = $state(false);
    let error = $state<string | null>(null);

    async function load() {
        jobs = await listFunctionJobs(rgId, functionId);
    }

    async function change(action: () => Promise<unknown>, failure: string) {
        busy = true;
        error = null;
        try {
            await action();
            await load();
        } catch (e) {
            error = e instanceof Error ? e.message : failure;
        } finally {
            busy = false;
        }
    }

    $effect(() => {
        if (auth.user) change(async () => {}, "Failed to load the queue");
    });
</script>

<section class="cx-section" aria-labelledby="fn-queue">
    <div class="cx-section__head">
        <div><h2 id="fn-queue">Queue</h2><p>Waiting or running calls, and calls that failed three times. Failed calls are kept for 14 days.</p></div>
        <button class="cx-btn cx-btn--secondary cx-btn--sm" type="button" disabled={busy} onclick={() => change(async () => {}, "Failed to load the queue")}>
            <RefreshCw class="cx-i" aria-hidden="true" />
            Refresh
        </button>
    </div>
    {#if error}<p class="cx-hint cx-hint--error" role="alert">{error}</p>{/if}
    <div class="cx-table-frame">
        <table class="cx-table cx-data-table">
            <thead><tr><th>Queued (UTC)</th><th>Status</th><th>Trigger</th><th>Attempts</th><th>Last error</th><th><span class="db-sr-only">Actions</span></th></tr></thead>
            <tbody>
                {#each jobs as job (job.id)}
                    <tr>
                        <td class="cx-num">{formatUtc(job.created_at)}</td>
                        <td><StatusIndicator {...STATUS[job.status]} /></td>
                        <td class="cx-soft">{INVOCATION_SOURCES[job.source]}</td>
                        <td class="cx-num">{job.attempts}</td>
                        <td class="cx-soft">{job.last_error ?? "-"}</td>
                        <td>
                            <div class="db-actions">
                                {#if job.status === "dead"}
                                    <button class="cx-icon-btn cx-icon-btn--sm" type="button" disabled={busy} aria-label="Run the call from {formatUtc(job.created_at)} again" title="Run again" onclick={() => change(() => retryFunctionJob(rgId, functionId, job.id), "Failed to run the call again")}>
                                        <RotateCcw class="cx-i" aria-hidden="true" />
                                    </button>
                                {/if}
                                <button class="cx-icon-btn cx-icon-btn--sm nd-danger" type="button" disabled={busy} aria-label="Discard the call from {formatUtc(job.created_at)}" title="Discard" onclick={() => change(() => deleteFunctionJob(rgId, functionId, job.id), "Failed to discard the call")}>
                                    <Trash2 class="cx-i" aria-hidden="true" />
                                </button>
                            </div>
                        </td>
                    </tr>
                {:else}
                    <tr><td colspan="6" class="cx-soft">The queue is empty.</td></tr>
                {/each}
            </tbody>
        </table>
    </div>
</section>
