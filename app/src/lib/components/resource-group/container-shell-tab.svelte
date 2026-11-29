<script lang="ts">
    import { onMount } from "svelte";
    import { Play, Terminal as TerminalIcon } from "@lucide/svelte";
    import { openWorkloadExecSocket, type Workload } from "$lib/api/resource-groups";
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
    <section class="cx-stage empty" aria-label="Shell unavailable">
        <div class="cx-stage__canvas"></div>
        <div class="empty__in">
            <span class="glow" aria-hidden="true"><TerminalIcon class="cx-i" /></span>
            <h2>Start the container to open a shell.</h2>
            <p>The shell runs inside {workload.service_name ?? workload.name} and closes when it stops.</p>
            <button class="cx-btn cx-btn--primary cx-btn--sm" type="button" style="margin-top: 8px" onclick={onstart}>
                <Play class="cx-i" aria-hidden="true" />
                Start container
            </button>
        </div>
    </section>
{:else}
    {#if error}<p class="cx-hint cx-hint--error">{error}</p>{/if}
    <div class="term term--fill" aria-label="Shell">
        <div bind:this={terminalElement}></div>
    </div>
{/if}
