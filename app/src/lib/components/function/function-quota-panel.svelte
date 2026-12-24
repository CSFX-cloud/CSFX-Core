<script lang="ts">
    import { auth } from "$lib/auth/store.svelte";
    import { getFunctionQuota, updateFunctionQuota, type FunctionQuota } from "$lib/api/functions";
    import { NumberInput } from "$lib/components/ui/number-input";

    const MIB_PER_GIB = 1024;

    let { rgId }: { rgId: string } = $props();

    let quota = $state<FunctionQuota | null>(null);
    let maxFunctions = $state<number | null>(null);
    let maxMemory = $state<number | null>(null);
    let saving = $state(false);
    let error = $state<string | null>(null);

    function show(loaded: FunctionQuota) {
        quota = loaded;
        maxFunctions = loaded.max_functions;
        maxMemory = loaded.max_memory_mib / MIB_PER_GIB;
    }

    async function run(action: () => Promise<FunctionQuota>, failure: string) {
        saving = true;
        error = null;
        try {
            show(await action());
        } catch (e) {
            error = e instanceof Error ? e.message : failure;
        } finally {
            saving = false;
        }
    }

    function save() {
        if (maxFunctions === null || maxMemory === null) return;
        const limits = { max_functions: maxFunctions, max_memory_mib: Math.round(maxMemory * MIB_PER_GIB) };
        run(() => updateFunctionQuota(rgId, limits), "Failed to save the limits");
    }

    $effect(() => {
        if (auth.user) run(() => getFunctionQuota(rgId), "Failed to load the limits");
    });
</script>

<section class="cx-panel st-panel" aria-labelledby="fn-quota">
    <div><h3 id="fn-quota">Function limits</h3><p>Upper limits for this resource group. Only system administrators can change them.</p></div>
    <form
        class="md__fields md__fields--two"
        onsubmit={(event) => {
            event.preventDefault();
            save();
        }}
    >
        <div class="cx-field">
            <label class="cx-label" for="fn-quota-count">Functions</label>
            <NumberInput class="cx-input" id="fn-quota-count" min={0} disabled={!quota} bind:value={maxFunctions} />
            <p class="cx-hint">{quota ? `${quota.used.functions} in use` : ""}</p>
        </div>
        <div class="cx-field">
            <label class="cx-label" for="fn-quota-memory">Memory in GiB</label>
            <NumberInput class="cx-input" id="fn-quota-memory" min={0} step="any" disabled={!quota} bind:value={maxMemory} />
            <p class="cx-hint">{quota ? `${(quota.used.memory_mib / MIB_PER_GIB).toFixed(1)} GiB reserved, memory times maximum instances` : ""}</p>
        </div>
        {#if error}<p class="cx-hint cx-hint--error md__span" role="alert">{error}</p>{/if}
        <div class="md__foot md__span">
            <button class="cx-btn cx-btn--secondary cx-btn--sm" type="submit" disabled={saving || !quota} aria-busy={saving}>Save</button>
        </div>
    </form>
</section>
