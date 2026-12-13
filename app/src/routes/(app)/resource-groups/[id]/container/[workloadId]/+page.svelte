<script lang="ts">
    import { onDestroy } from "svelte";
    import { Play, RefreshCw, Square, Trash2 } from "@lucide/svelte";
    import { page } from "$app/state";
    import { goto } from "$app/navigation";
    import { auth } from "$lib/auth/store.svelte";
    import { getNode } from "$lib/api/nodes";
    import { deleteWorkload, restartWorkload, stopWorkload } from "$lib/api/resource-groups";
    import WorkloadInsightsTab from "$lib/components/workload/workload-insights-tab.svelte";
    import ContainerLogsTab from "$lib/components/resource-group/container-logs-tab.svelte";
    import ContainerNetworkTab from "$lib/components/resource-group/container-network-tab.svelte";
    import ContainerSettingsTab from "$lib/components/resource-group/container-settings-tab.svelte";
    import StorageUsageTab from "$lib/components/resource-group/storage-usage-tab.svelte";
    import WorkloadTimeline from "$lib/components/workload/workload-timeline.svelte";
    import ContainerShellTab from "$lib/components/resource-group/container-shell-tab.svelte";
    import { useResourceGroupState } from "$lib/components/resource-group/rg-state.svelte";
    import { breadcrumb } from "$lib/components/shell/breadcrumb.svelte";
    import ServiceIcon from "$lib/components/shell/service-icon.svelte";
    import WorkloadHero, { type MetaItem } from "$lib/components/workload/workload-hero.svelte";
    import PageTabs from "$lib/components/design-system/page-tabs.svelte";
    import { formatUtc } from "$lib/utils/format";
    import { storageRows } from "$lib/utils/storage";
    import { knownWorkloadIcon } from "$lib/utils/image-icon";

    type Tab = "logs" | "events" | "shell" | "insights" | "network" | "storage" | "settings";

    const POLL_INTERVAL_MS = 5000;
    const rg = useResourceGroupState();
    const workloadId = $derived(page.params.workloadId);

    let tab = $state<Tab>("logs");
    let actionError = $state<string | null>(null);
    let actionBusy = $state(false);
    let nodeName = $state<string | null>(null);

    let knownName = $state<string | null>(null);

    const container = $derived(rg.workloads.find((workload) => workload.id === workloadId) ?? null);

    $effect(() => {
        if (container) {
            knownName = container.name;
            return;
        }
        const successor = knownName ? rg.workloads.find((workload) => workload.name === knownName) : null;
        if (successor) goto(`/resource-groups/${rg.rgId}/container/${successor.id}`, { replaceState: true });
    });
    const name = $derived(container?.service_name ?? container?.name ?? "");
    const stopped = $derived(container?.desired_state === "stopped" || container?.status === "stopped");
    const tabs = $derived<{ id: Tab; label: string }[]>([
        { id: "logs", label: "Logs" },
        { id: "events", label: "Events" },
        { id: "shell", label: "Shell" },
        { id: "insights", label: "Performance" },
        { id: "network", label: "Network" },
        { id: "storage", label: "Storage" },
        ...(container?.stack_id ? [] : [{ id: "settings" as Tab, label: "Settings" }]),
    ]);
    const storage = $derived(container ? storageRows([container], rg.volumes) : []);
    const available = $derived(rg.volumes.filter((volume) => !volume.attached_to_workload && volume.status === "available"));
    const meta = $derived<MetaItem[]>([
        { label: "Image", text: container?.image ?? "" },
        { label: "Group", text: rg.group?.name ?? "Resource group", href: `/resource-groups/${rg.rgId}` },
        ...(nodeName ? [{ label: "Node", text: nodeName, newline: true }] : []),
        ...(container ? [{ label: "Created", text: `${formatUtc(container.created_at)} UTC`, newline: !nodeName }] : []),
    ]);

    async function runAction(action: (id: string) => Promise<unknown>, failure: string) {
        if (!container) return false;
        actionBusy = true;
        actionError = null;
        try {
            await action(container.id);
            await rg.load();
            return true;
        } catch (e) {
            actionError = e instanceof Error ? e.message : failure;
            return false;
        } finally {
            actionBusy = false;
        }
    }

    async function remove() {
        if (!confirm(`Delete ${name}?`)) return;
        if (await runAction(deleteWorkload, "Failed to delete container")) goto(`/resource-groups/${rg.rgId}`);
    }

    $effect(() => {
        const agentId = container?.assigned_agent_id;
        if (!agentId || !auth.user) return;
        getNode(agentId)
            .then((node) => (nodeName = node.name))
            .catch(() => (nodeName = null));
    });

    $effect(() => {
        breadcrumb.set(rg.group && name ? `${rg.group.name} / ${name}` : null);
        return () => breadcrumb.set(null);
    });

    const pollInterval = setInterval(rg.load, POLL_INTERVAL_MS);

    onDestroy(() => clearInterval(pollInterval));
</script>

<div class="db-content">
    {#if rg.loading}
        <div class="db-skeleton sv-skeleton" aria-hidden="true"></div>
    {:else if !container}
        <p class="cx-hint cx-hint--error">Container not found.</p>
    {:else}
        <WorkloadHero kind="Container" title={name} id={container.id} status={container.status} reason={container.status_reason} {meta}>
            {#snippet lead()}
                <ServiceIcon name="docker-containers" plain brand={knownWorkloadIcon(container.image, container.runtime_class)} />
            {/snippet}
            {#snippet actions()}
                {#if stopped}
                    <button class="cx-icon-btn" type="button" disabled={actionBusy} aria-label="Start" title="Start" onclick={() => runAction(restartWorkload, "Failed to start container")}>
                        <Play class="cx-i" aria-hidden="true" />
                    </button>
                {:else}
                    <button class="cx-icon-btn" type="button" disabled={actionBusy} aria-label="Stop" title="Stop" onclick={() => runAction(stopWorkload, "Failed to stop container")}>
                        <Square class="cx-i" aria-hidden="true" />
                    </button>
                {/if}
                <button class="cx-icon-btn" type="button" disabled={actionBusy} aria-label="Restart" title="Restart" onclick={() => runAction(restartWorkload, "Failed to restart container")}>
                    <RefreshCw class="cx-i" aria-hidden="true" />
                </button>
                <button class="cx-icon-btn nd-danger" type="button" disabled={actionBusy} aria-label="Delete" title="Delete" onclick={remove}>
                    <Trash2 class="cx-i" aria-hidden="true" />
                </button>
            {/snippet}
            <PageTabs {tabs} active={tab} label="Container sections" onselect={(id) => (tab = id)} />
        </WorkloadHero>

        {#if actionError}<p class="cx-hint cx-hint--error">{actionError}</p>{/if}
        {#if container?.rollout_error}<p class="cx-hint cx-hint--error">{container.rollout_error}</p>{/if}

        {#if tab === "logs"}
            <ContainerLogsTab workloadId={container.id} running={!stopped} />
        {:else if tab === "events"}
            <WorkloadTimeline workload={container} />
        {:else if tab === "shell"}
            <ContainerShellTab workload={container} onstart={() => runAction(restartWorkload, "Failed to start container")} />
        {:else if tab === "insights"}
            <WorkloadInsightsTab workload={container} />
        {:else if tab === "network"}
            <ContainerNetworkTab workload={container} rgId={rg.rgId} groupName={rg.group?.name ?? "the group"} cidr={rg.group?.internal_cidr ?? "—"} />
        {:else if tab === "storage"}
            <StorageUsageTab rows={storage} title={name} rgId={rg.rgId} workload={container} {available} restart={() => restartWorkload(container.id)} onChanged={rg.load} />
        {:else}
            <ContainerSettingsTab workload={container} onRedeployed={rg.load} />
        {/if}
    {/if}
</div>
