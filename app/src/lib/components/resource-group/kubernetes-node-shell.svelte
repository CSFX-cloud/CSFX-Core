<script lang="ts">
    import { onMount } from "svelte";
    import { openNodeShell, type ClusterNode } from "$lib/api/kubernetes";
    import { startTerminalSession } from "$lib/components/terminal/terminal-session";

    let { groupId, clusterId, node }: { groupId: string; clusterId: string; node: ClusterNode } = $props();

    let error = $state<string | null>(null);
    let terminalElement = $state<HTMLDivElement | null>(null);

    onMount(() => {
        if (!terminalElement) return;
        const session = startTerminalSession(terminalElement, () => openNodeShell(groupId, clusterId, node.id), (message) => (error = message));
        return () => {
            session.then((cleanup) => cleanup());
        };
    });
</script>

{#if error}<p class="cx-hint cx-hint--error">{error}</p>{/if}
<div class="term term--fill" aria-label="Shell on {node.name}">
    <div bind:this={terminalElement}></div>
</div>
