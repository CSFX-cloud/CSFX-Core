<script lang="ts">
    import { onDestroy, onMount } from "svelte";
    import { getWorkloadVncUrl } from "$lib/api/resource-groups";

    let {
        workloadId,
        viewOnly = false,
    }: { workloadId: string; viewOnly?: boolean } = $props();

    let container = $state<HTMLDivElement | null>(null);
    let error = $state<string | null>(null);
    let rfb: import("@novnc/novnc").default | null = null;

    onMount(async () => {
        if (!container) return;
        try {
            const url = await getWorkloadVncUrl(workloadId);
            const { default: RFB } = await import("@novnc/novnc");
            rfb = new RFB(container, url);
            rfb.scaleViewport = true;
            rfb.background = "transparent";
            rfb.viewOnly = viewOnly;
            rfb.addEventListener("disconnect", () => {
                error = "Console disconnected";
            });
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to connect to console";
        }
    });

    onDestroy(() => {
        rfb?.disconnect();
        rfb = null;
    });
</script>

<div class="vm-console__view">
    {#if error}
        <p class="cx-hint cx-hint--error vm-console__error">{error}</p>
    {/if}
    <div class="vm-console__canvas" bind:this={container}></div>
</div>
