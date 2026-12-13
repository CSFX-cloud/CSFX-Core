<script lang="ts">
    import { onMount } from "svelte";
    import { openWorkloadSerialSocket } from "$lib/api/resource-groups";
    import { startTerminalSession } from "$lib/components/terminal/terminal-session";

    let { workloadId }: { workloadId: string } = $props();

    let error = $state<string | null>(null);
    let terminalElement = $state<HTMLDivElement | null>(null);

    onMount(() => {
        if (!terminalElement) return;
        const session = startTerminalSession(terminalElement, () => openWorkloadSerialSocket(workloadId), (message) => (error = message));
        return () => {
            session.then((cleanup) => cleanup());
        };
    });
</script>

<div class="vm-console__view">
    {#if error}
        <p class="cx-hint cx-hint--error vm-console__error">{error}</p>
    {/if}
    <div class="vm-console__canvas vm-console__canvas--terminal" bind:this={terminalElement}></div>
</div>
