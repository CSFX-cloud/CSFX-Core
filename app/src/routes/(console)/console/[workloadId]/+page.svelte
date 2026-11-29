<script lang="ts">
    import { onDestroy, onMount } from "svelte";
    import { page } from "$app/state";
    import { listWorkloads, type Workload } from "$lib/api/resource-groups";
    import VmConsolePanel from "$lib/components/vm/vm-console-panel.svelte";

    const POLL_INTERVAL_MS = 5000;
    const workloadId = page.params.workloadId ?? "";
    const initialMode = page.url.searchParams.get("mode") === "serial" ? "serial" : "screen";

    let workload = $state<Workload | null>(null);
    let loading = $state(true);
    let error = $state<string | null>(null);

    async function load() {
        try {
            workload = (await listWorkloads()).find((candidate) => candidate.id === workloadId) ?? null;
            error = null;
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to load VM";
        } finally {
            loading = false;
        }
    }

    const pollInterval = setInterval(load, POLL_INTERVAL_MS);

    onMount(load);
    onDestroy(() => clearInterval(pollInterval));
</script>

<svelte:head>
    <title>{workload ? `${workload.service_name ?? workload.name} console` : "VM console"}</title>
</svelte:head>

{#if error}
    <p class="cx-hint cx-hint--error">{error}</p>
{:else if workload}
    <VmConsolePanel {workload} onchange={load} {initialMode} standalone />
{:else if !loading}
    <p class="cx-hint cx-hint--error">VM not found.</p>
{/if}
