<script lang="ts">
    import { untrack } from "svelte";
    import { ExternalLink, Monitor, Play } from "@lucide/svelte";
    import { auth } from "$lib/auth/store.svelte";
    import { restartWorkload, type Workload } from "$lib/api/resource-groups";
    import VncConsole from "$lib/components/vnc-console.svelte";
    import VmSerialConsole from "$lib/components/vm/vm-serial-console.svelte";
    import WorkloadTabs from "$lib/components/workload/workload-tabs.svelte";

    type Mode = "screen" | "serial";

    const MODES: { id: Mode; label: string }[] = [
        { id: "screen", label: "Screen" },
        { id: "serial", label: "Serial shell" },
    ];
    const WINDOW_FEATURES = "popup,width=1100,height=720";

    type Props = { workload: Workload; onchange: () => unknown; initialMode?: Mode; standalone?: boolean };

    let { workload, onchange, initialMode = "screen", standalone = false }: Props = $props();

    let mode = $state<Mode>(untrack(() => initialMode));
    let busy = $state(false);
    let error = $state<string | null>(null);

    const live = $derived(workload.status === "running" && !!auth.user);

    function openWindow() {
        window.open(`/console/${workload.id}?mode=${mode}`, `csfx-console-${workload.id}`, WINDOW_FEATURES);
        mode = "screen";
    }

    async function start() {
        busy = true;
        error = null;
        try {
            await restartWorkload(workload.id);
            await onchange();
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to start VM";
        } finally {
            busy = false;
        }
    }
</script>

<section class="vm-console" class:vm-console--fill={standalone} aria-label="Console">
    <div class="term__bar">
        <WorkloadTabs tabs={MODES} active={mode} label="Console type" onselect={(id) => (mode = id)} />
        {#if !standalone}
            <button class="cx-btn cx-btn--secondary cx-btn--sm" type="button" onclick={openWindow}>
                <ExternalLink class="cx-i" aria-hidden="true" />Open in new window
            </button>
        {/if}
    </div>
    {#if error}<p class="cx-hint cx-hint--error">{error}</p>{/if}
    {#if live}
        <div class="vm-console__screen">
            {#if mode === "serial"}
                <VmSerialConsole workloadId={workload.id} />
            {:else}
                <VncConsole workloadId={workload.id} />
            {/if}
        </div>
    {:else}
        <section class="cx-stage empty vm-console__screen" aria-label="Console unavailable">
            <div class="cx-stage__canvas"></div>
            <div class="empty__in">
                <span class="glow" aria-hidden="true"><Monitor class="cx-i" /></span>
                <h2>Start the VM to open its console.</h2>
                <p>The console shows the VM's screen and takes keyboard input while it runs.</p>
                <button class="cx-btn cx-btn--primary cx-btn--sm" type="button" style="margin-top: 8px" disabled={busy} onclick={start}>
                    <Play class="cx-i" aria-hidden="true" />Start VM
                </button>
            </div>
        </section>
    {/if}
</section>
