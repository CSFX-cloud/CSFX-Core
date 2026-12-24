<script lang="ts">
    import type { FunctionRequest } from "$lib/api/functions";
    import { Select } from "$lib/components/ui/select";
    import { HTTP_METHODS } from "$lib/utils/functions";

    let { idPrefix, request = $bindable() }: { idPrefix: string; request: FunctionRequest } = $props();
</script>

<div class="cx-form__row">
    <div><label for="{idPrefix}-path">Request</label><p>Method and path the function receives.</p></div>
    <div class="cx-form__fields fn-request">
        <Select class="cx-control" aria-label="Method" bind:value={request.method} options={HTTP_METHODS} />
        <input class="cx-control cx-mono" id="{idPrefix}-path" autocomplete="off" required pattern="/.*" title="Starts with a slash" bind:value={request.path} />
    </div>
</div>
<div class="cx-form__row">
    <div><label for="{idPrefix}-body">Body</label><p>Sent as JSON. Leave it empty for a request without a body.</p></div>
    <div class="cx-form__fields">
        <textarea class="cx-control cx-mono" id="{idPrefix}-body" placeholder={'{"name": "csfx"}'} bind:value={request.body}></textarea>
    </div>
</div>

<style>
    .fn-request {
        display: grid;
        grid-template-columns: 120px 1fr;
        gap: var(--space-3);
    }
</style>
