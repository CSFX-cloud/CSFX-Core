<script lang="ts">
    import { goto } from "$app/navigation";
    import { createFunction, type FunctionRuntime, type FunctionSettings } from "$lib/api/functions";
    import FunctionSettingsForm from "$lib/components/function/function-settings-form.svelte";
    import AddPage from "$lib/components/resource-group/add-page.svelte";
    import { useResourceGroupState } from "$lib/components/resource-group/rg-state.svelte";
    import { Select } from "$lib/components/ui/select";
    import { RUNTIMES } from "$lib/utils/functions";

    const DEFAULTS = { memory_mib: 256, timeout_seconds: 30, min_instances: 0, max_instances: 10, env_vars: {} };

    const rg = useResourceGroupState();

    let name = $state("");
    let runtime = $state<FunctionRuntime>("nodejs");

    async function create(settings: FunctionSettings) {
        const created = await createFunction(rg.rgId, { name: name.trim(), runtime, ...settings });
        await rg.load();
        await goto(`/resource-groups/${rg.rgId}/function/${created.id}?tab=${runtime === "image" ? "versions" : "code"}`);
    }
</script>

<AddPage type="function" title="Create a function">
    <div class="cx-form">
        <div class="cx-form__row">
            <div><label for="fn-name">Name</label><p>Lowercase letters, digits and hyphens.</p></div>
            <div class="cx-form__fields"><input class="cx-control" id="fn-name" placeholder="send-invoice" autocomplete="off" bind:value={name} /></div>
        </div>
        <div class="cx-form__row">
            <div><label for="fn-runtime">Runtime</label><p>Cannot be changed later. You add the code in the next step.</p></div>
            <div class="cx-form__fields"><Select class="cx-control" id="fn-runtime" bind:value={runtime} options={RUNTIMES} /></div>
        </div>
    </div>
    {#key runtime}
        <FunctionSettingsForm
            {runtime}
            initial={{ ...DEFAULTS, handler: RUNTIMES.find((candidate) => candidate.value === runtime)?.handler ?? null }}
            submitLabel="Create function"
            busyLabel="Creating"
            failure="Failed to create the function"
            disabled={name.trim() === ""}
            save={create}
        />
    {/key}
</AddPage>
