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

<div class="flex flex-col h-full">
    {#if error}
        <p class="px-4 py-2 text-xs text-destructive shrink-0">{error}</p>
    {/if}
    <div class="flex-1 min-h-0 p-2" bind:this={terminalElement}></div>
</div>
