<script lang="ts">
    import { Play } from "@lucide/svelte";
    import { invokeFunction, queueFunction, type InvokeResult } from "$lib/api/functions";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import { emptyRequest, formatMilliseconds, responseTone } from "$lib/utils/functions";
    import OutputBlock from "./output-block.svelte";
    import RequestFields from "./request-fields.svelte";

    let { rgId, functionId, deployed }: { rgId: string; functionId: string; deployed: boolean } = $props();

    let request = $state(emptyRequest());
    let queued = $state(false);
    let running = $state(false);
    let result = $state<InvokeResult | null>(null);
    let jobId = $state<string | null>(null);
    let error = $state<string | null>(null);

    const responseText = $derived.by(() => {
        if (!result?.body) return "Empty body";
        return result.is_base64 ? `Binary response, shown as Base64:\n${result.body}` : result.body;
    });

    async function run() {
        running = true;
        error = null;
        result = null;
        jobId = null;
        try {
            if (queued) jobId = (await queueFunction(rgId, functionId, request)).job_id;
            else result = await invokeFunction(rgId, functionId, request);
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to call the function";
        } finally {
            running = false;
        }
    }
</script>

<div class="cx-sections">
    <section class="cx-section" aria-labelledby="fn-test">
        <div class="cx-section__head"><div><h2 id="fn-test">Call the function</h2><p>Runs the active version with this request.</p></div></div>
        <form
            class="cx-form"
            onsubmit={(event) => {
                event.preventDefault();
                run();
            }}
        >
            <RequestFields idPrefix="fn-test" bind:request />
            <div class="cx-form__foot">
                <label class="cx-check"><input type="checkbox" bind:checked={queued} /> Queue the call and retry failures</label>
                <button class="cx-btn cx-btn--primary cx-btn--sm" type="submit" disabled={running || !deployed} aria-busy={running}>
                    <Play class="cx-i" aria-hidden="true" />
                    {running ? "Running" : "Run"}
                </button>
            </div>
        </form>
        {#if !deployed}<p class="cx-hint">Deploy a version first.</p>{/if}
    </section>

    <div aria-live="polite">
        {#if error}<p class="cx-hint cx-hint--error">{error}</p>{/if}
        {#if jobId}<p class="cx-hint">Queued as job {jobId}. The result appears under Logs.</p>{/if}
        {#if result}
            <section class="cx-section" aria-labelledby="fn-result">
                <div class="cx-section__head">
                    <div>
                        <h2 id="fn-result">Response</h2>
                        <p>{formatMilliseconds(result.duration_ms)}{result.cold_start ? ", cold start" : ""}</p>
                    </div>
                    <StatusIndicator tone={responseTone(result.status)} label={String(result.status)} />
                </div>
                <OutputBlock label="Response body" text={responseText} />
                {#if result.logs}
                    <h3 class="cx-label">Log output</h3>
                    <OutputBlock label="Log output" text={result.logs} />
                {/if}
            </section>
        {/if}
    </div>
</div>
