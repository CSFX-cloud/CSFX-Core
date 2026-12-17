<script lang="ts">
    import { page } from "$app/state";
    import { auth } from "$lib/auth/store.svelte";
    import { poll } from "$lib/polling/poller";
    import { provideResourceGroupState, ResourceGroupState } from "$lib/components/resource-group/rg-state.svelte";

    const TRANSIENT_INTERVAL_MS = 2000;
    const DETAIL_INTERVAL_MS = 5000;
    const DETAIL_ROUTE = /\/(container\/\[workloadId\]|vm\/\[workloadId\]|stack\/\[stackId\])$/;

    let { children } = $props();

    const rg = new ResourceGroupState(page.params.id ?? "");
    provideResourceGroupState(rg);

    let loadStarted = false;

    $effect(() => {
        void page.url.pathname;
        rg.actionError = null;
    });
    const pollInterval = $derived(rg.hasTransientStatus ? TRANSIENT_INTERVAL_MS : DETAIL_ROUTE.test(page.route.id ?? "") ? DETAIL_INTERVAL_MS : null);

    $effect(() => {
        if (auth.user && !loadStarted) {
            loadStarted = true;
            rg.load();
            rg.loadOwnership();
        }
    });

    $effect(() => {
        if (pollInterval) return poll([rg.load, pollInterval]);
    });
</script>

{@render children()}
