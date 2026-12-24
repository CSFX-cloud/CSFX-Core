<script lang="ts">
    import { untrack } from "svelte";
    import type { FunctionRuntime, FunctionSettings } from "$lib/api/functions";
    import { NumberInput } from "$lib/components/ui/number-input";
    import { formatEnvText, parseEnvText } from "$lib/utils/env-vars";

    type Props = {
        runtime: FunctionRuntime;
        initial: Omit<FunctionSettings, "env_vars"> & { env_vars: Record<string, string> | null };
        submitLabel: string;
        busyLabel: string;
        failure: string;
        disabled?: boolean;
        save: (settings: FunctionSettings) => Promise<unknown>;
    };

    let { runtime, initial, submitLabel, busyLabel, failure, disabled = false, save }: Props = $props();

    const start = untrack(() => initial);

    let handler = $state(start.handler ?? "");
    let memory = $state<number | null>(start.memory_mib);
    let timeout = $state<number | null>(start.timeout_seconds);
    let minInstances = $state<number | null>(start.min_instances);
    let maxInstances = $state<number | null>(start.max_instances);
    let environment = $state(formatEnvText(start.env_vars));
    let saving = $state(false);
    let error = $state<string | null>(null);

    async function submit() {
        saving = true;
        error = null;
        try {
            if (memory === null || timeout === null || minInstances === null || maxInstances === null) {
                throw new Error("Memory, timeout and instances are required");
            }
            await save({
                handler: runtime === "image" ? null : handler.trim(),
                memory_mib: memory,
                timeout_seconds: timeout,
                min_instances: minInstances,
                max_instances: maxInstances,
                env_vars: parseEnvText(environment),
            });
        } catch (e) {
            error = e instanceof Error ? e.message : failure;
        } finally {
            saving = false;
        }
    }
</script>

<form
    class="cx-form"
    onsubmit={(event) => {
        event.preventDefault();
        submit();
    }}
>
    {#if runtime !== "image"}
        <div class="cx-form__row">
            <div><label for="fn-handler">Handler</label><p>File and exported function, written as file.function.</p></div>
            <div class="cx-form__fields">
                <input class="cx-control cx-mono" id="fn-handler" autocomplete="off" required bind:value={handler} />
            </div>
        </div>
    {/if}
    <div class="cx-form__row">
        <div><label for="fn-memory">Memory in MiB</label><p>Every running instance reserves this much.</p></div>
        <div class="cx-form__fields"><NumberInput class="cx-control" id="fn-memory" min={128} max={8192} step={64} bind:value={memory} /></div>
    </div>
    <div class="cx-form__row">
        <div><label for="fn-timeout">Timeout in seconds</label><p>A call that takes longer is stopped.</p></div>
        <div class="cx-form__fields"><NumberInput class="cx-control" id="fn-timeout" min={1} max={900} bind:value={timeout} /></div>
    </div>
    <div class="cx-form__row">
        <div><label for="fn-min">Instances</label><p>Minimum kept warm, and maximum that run at the same time. Zero scales to nothing.</p></div>
        <div class="cx-form__fields fn-pair">
            <NumberInput class="cx-control" id="fn-min" aria-label="Minimum instances" min={0} max={100} bind:value={minInstances} />
            <NumberInput class="cx-control" aria-label="Maximum instances" min={1} max={100} bind:value={maxInstances} />
        </div>
    </div>
    <div class="cx-form__row">
        <div><label for="fn-env">Environment variables</label><p>One KEY=value per line. Plain values are shown masked, keep them to leave a value unchanged.</p></div>
        <div class="cx-form__fields">
            <textarea class="cx-control" id="fn-env" placeholder="KEY=value or KEY=vault://<vault-id>/<secret-name>" aria-describedby="fn-env-hint" bind:value={environment}></textarea>
            <p id="fn-env-hint">Reference a vault secret as KEY=vault://&lt;vault-id&gt;/&lt;secret-name&gt;. A changed secret reaches the function within about a minute.</p>
        </div>
    </div>
    {#if error}<p class="cx-hint cx-hint--error fn-error" role="alert">{error}</p>{/if}
    <div class="cx-form__foot">
        <button class="cx-btn cx-btn--primary cx-btn--sm" type="submit" disabled={saving || disabled} aria-busy={saving}>{saving ? busyLabel : submitLabel}</button>
    </div>
</form>

<style>
    .fn-pair {
        display: grid;
        grid-template-columns: 1fr 1fr;
        gap: var(--space-3);
    }
    .fn-error {
        padding: 0 var(--space-4);
    }
</style>
