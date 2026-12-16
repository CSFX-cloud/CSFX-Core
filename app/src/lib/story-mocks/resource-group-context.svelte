<script lang="ts">
    import { onMount, untrack, type Snippet } from "svelte";
    import { provideResourceGroupState } from "$lib/components/resource-group/rg-state.svelte";
    import type { ResourceGroupState } from "$lib/components/resource-group/rg-state.svelte";
    import { liveWorkloads, sampleGroupState } from "./resource-group-fixtures";

    const TICK_MS = 1000;

    type Inventory = Partial<Pick<ResourceGroupState, "gateways" | "vaults" | "registries">>;

    let { inventory = {}, children }: { inventory?: Inventory; children: Snippet } = $props();

    const state = sampleGroupState();
    Object.assign(state, untrack(() => inventory));

    provideResourceGroupState(state);

    onMount(() => {
        const timer = setInterval(() => (state.workloads = liveWorkloads()), TICK_MS);
        return () => clearInterval(timer);
    });
</script>

{@render children()}
