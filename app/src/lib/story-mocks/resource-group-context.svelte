<script lang="ts">
    import { onMount, type Snippet } from "svelte";
    import { provideResourceGroupState } from "$lib/components/resource-group/rg-state.svelte";
    import { liveWorkloads, sampleGroupState } from "./resource-group-fixtures";

    const TICK_MS = 1000;

    let { children }: { children: Snippet } = $props();

    const state = sampleGroupState();

    provideResourceGroupState(state);

    onMount(() => {
        const timer = setInterval(() => (state.workloads = liveWorkloads()), TICK_MS);
        return () => clearInterval(timer);
    });
</script>

{@render children()}
