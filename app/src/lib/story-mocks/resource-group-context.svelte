<script lang="ts">
    import { onMount, untrack, type Snippet } from "svelte";
    import { provideResourceGroupState } from "$lib/components/resource-group/rg-state.svelte";
    import type { Gateway } from "$lib/api/ingress";
    import { liveWorkloads, sampleGroupState } from "./resource-group-fixtures";

    const TICK_MS = 1000;

    let { gateways = [], children }: { gateways?: Gateway[]; children: Snippet } = $props();

    const state = sampleGroupState();
    state.gateways = untrack(() => gateways);

    provideResourceGroupState(state);

    onMount(() => {
        const timer = setInterval(() => (state.workloads = liveWorkloads()), TICK_MS);
        return () => clearInterval(timer);
    });
</script>

{@render children()}
