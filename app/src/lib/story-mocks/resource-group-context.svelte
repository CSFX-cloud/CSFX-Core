<script lang="ts">
    import type { Snippet } from "svelte";
    import { provideResourceGroupState } from "$lib/components/resource-group/rg-state.svelte";
    import { sampleGroupState } from "./resource-group-fixtures";

    let { children }: { children: Snippet } = $props();

    provideResourceGroupState(sampleGroupState());
</script>

{@render children()}
