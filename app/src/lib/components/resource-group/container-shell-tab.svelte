<script lang="ts">
    import { onMount } from "svelte";
    import { Play, Terminal as TerminalIcon } from "@lucide/svelte";
    import { openWorkloadExecSocket, type Workload } from "$lib/api/resource-groups";
    import EmptyState from "$lib/components/design-system/empty-state.svelte";
    import { startTerminalSession } from "$lib/components/terminal/terminal-session";

    let { workload, onstart }: { workload: Workload; onstart: () => void } = $props();

    let error = $state<string | null>(null);
    let terminalElement = $state<HTMLDivElement | null>(null);

    const running = $derived(workload.status === "running");

    onMount(() => {
        if (!terminalElement || !running) return;
        const session = startTerminalSession(terminalElement, () => openWorkloadExecSocket(workload.id), (message) => (error = message));
        return () => {
            session.then((cleanup) => cleanup());
        };
    });
</script>

{#if !running}
    <EmptyState icon={TerminalIcon} title="Start the container to open a shell." description="The shell runs inside {workload.service_name ?? workload.name} and closes when it stops.">
        <button class="cx-btn cx-btn--primary cx-btn--sm" type="button" onclick={onstart}>
            <Play class="cx-i" aria-hidden="true" />
            Start container
        </button>
    </EmptyState>
{:else}
    {#if error}<p class="cx-hint cx-hint--error">{error}</p>{/if}
    <div class="term term--fill" aria-label="Shell">
        <div bind:this={terminalElement}></div>
    </div>
{/if}
