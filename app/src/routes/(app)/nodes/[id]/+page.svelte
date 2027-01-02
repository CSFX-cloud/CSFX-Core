<script lang="ts">
    import { untrack } from "svelte";
    import { page } from "$app/state";
    import { goto } from "$app/navigation";
    import { auth } from "$lib/auth/store.svelte";
    import {
        clearMaintenance as clearNodeMaintenance,
        listEvents,
        resolveEvent,
        setMaintenance,
        type AlertEvent,
    } from "$lib/api/events";
    import {
        cordonNode,
        drainNode,
        getNode,
        getNodeDisks,
        powerOffNode,
        rebootNode,
        removeNode,
        renameNode,
        setNodeZone,
        uncordonNode,
        type DiskInfo,
        type Node,
    } from "$lib/api/nodes";
    import { listWorkloads, type Workload } from "$lib/api/resource-groups";
    import ErrorState from "$lib/components/design-system/error-state.svelte";
    import PageTabs from "$lib/components/design-system/page-tabs.svelte";
    import { breadcrumb } from "$lib/components/shell/breadcrumb.svelte";
    import NodeAlertsTab from "$lib/components/nodes/detail/node-alerts-tab.svelte";
    import NodeDetailHeader from "$lib/components/nodes/detail/node-detail-header.svelte";
    import NodeHardwareTab from "$lib/components/nodes/detail/node-hardware-tab.svelte";
    import { NodeLiveMetrics } from "$lib/components/nodes/detail/node-live.svelte";
    import NodeMaintenanceDialog from "$lib/components/nodes/detail/node-maintenance-dialog.svelte";
    import NodeTextDialog from "$lib/components/nodes/detail/node-text-dialog.svelte";
    import NodeNetworkTab from "$lib/components/nodes/detail/node-network-tab.svelte";
    import NodeStorageTab from "$lib/components/nodes/detail/node-storage-tab.svelte";
    import NodeSummaryTab from "$lib/components/nodes/detail/node-summary-tab.svelte";
    import NodeWorkloadsTab from "$lib/components/nodes/detail/node-workloads-tab.svelte";
    import { NODE_TABS, type NodeActions, type NodeTab } from "$lib/components/nodes/detail/types";
    import { maintenanceLabel, ZONE_HINT, ZONE_PATTERN } from "$lib/utils/nodes";

    const nodeId: string = page.params.id ?? "";
    const MAINTENANCE_TICK_MS = 30000;
    const NAME_PATTERN = /^[A-Za-z0-9]([A-Za-z0-9-]{0,61}[A-Za-z0-9])?$/;
    const live = new NodeLiveMetrics(nodeId);

    const requestedTab = page.url.searchParams.get("tab");
    let activeTab = $state<NodeTab>(NODE_TABS.find((tab) => tab.id === requestedTab)?.id ?? "summary");

    let node = $state<Node | null>(null);
    let loading = $state(true);
    let error = $state<string | null>(null);
    let actionBusy = $state(false);
    let actionError = $state<string | null>(null);

    let alerts = $state<AlertEvent[]>([]);
    let alertsLoading = $state(true);
    let alertsError = $state<string | null>(null);

    let workloads = $state<Workload[]>([]);
    let workloadsLoading = $state(true);
    let workloadsError = $state<string | null>(null);

    let disks = $state<DiskInfo[]>([]);
    let disksLoading = $state(false);
    let disksError = $state<string | null>(null);
    let disksLoaded = false;

    let maintenanceDialog = $state<ReturnType<typeof NodeMaintenanceDialog> | null>(null);
    let maintenanceError = $state<string | null>(null);
    let renameDialog = $state<ReturnType<typeof NodeTextDialog> | null>(null);
    let renameError = $state<string | null>(null);
    let zoneDialog = $state<ReturnType<typeof NodeTextDialog> | null>(null);
    let zoneError = $state<string | null>(null);
    let now = $state(Date.now());

    const openAlerts = $derived(alerts.filter((alert) => alert.status === "open"));
    const inMaintenance = $derived(node?.maintenance_until != null && new Date(node.maintenance_until).getTime() > now);
    const maintenanceRemaining = $derived(inMaintenance && node?.maintenance_until ? maintenanceLabel(node.maintenance_until) || null : null);
    const tabs = $derived(NODE_TABS.map((tab) => (tab.id === "alerts" && openAlerts.length ? { ...tab, count: openAlerts.length } : tab)));

    async function load<T>(task: () => Promise<T>, apply: (value: T) => void, fail: (message: string) => void, fallback: string) {
        try {
            apply(await task());
        } catch (e) {
            fail(e instanceof Error ? e.message : fallback);
        }
    }

    async function loadNode() {
        await load(() => getNode(nodeId), (value) => (node = value), (message) => (error = message), "Failed to load node");
        loading = false;
    }

    async function loadAlerts() {
        await load(() => listEvents({ agentId: nodeId }), (value) => (alerts = value), (message) => (alertsError = message), "Failed to load alerts");
        alertsLoading = false;
    }

    async function loadWorkloads() {
        await load(
            () => listWorkloads({ agentId: nodeId }),
            (value) => (workloads = value),
            (message) => (workloadsError = message),
            "Failed to load workloads",
        );
        workloadsLoading = false;
    }

    function applyDisks(value: DiskInfo[]) {
        disks = value;
        disksLoaded = true;
    }

    async function loadDisks() {
        if (disksLoaded) return;
        disksLoading = true;
        await load(() => getNodeDisks(nodeId), applyDisks, (message) => (disksError = message), "Failed to load disks");
        disksLoading = false;
    }

    async function resolveAlert(eventId: string) {
        await load(() => resolveEvent(eventId), () => loadAlerts(), (message) => (alertsError = message), "Failed to resolve alert");
    }

    async function runAction(task: (id: string) => Promise<void>, fallback: string, confirmation?: string, refresh = true) {
        if (!node || (confirmation && !confirm(confirmation))) return;
        actionBusy = true;
        actionError = null;
        try {
            await task(node.id);
            if (refresh) node = await getNode(nodeId);
        } catch (e) {
            actionError = e instanceof Error ? e.message : fallback;
        } finally {
            actionBusy = false;
        }
    }

    async function startMaintenance(minutes: number) {
        maintenanceError = null;
        await runAction((id) => setMaintenance(id, minutes), "Failed to set maintenance");
        if (!actionError) maintenanceDialog?.close();
        maintenanceError = actionError;
    }

    async function rename(name: string) {
        renameError = null;
        await runAction((id) => renameNode(id, name), "Failed to rename node");
        if (!actionError) renameDialog?.close();
        renameError = actionError;
    }

    async function changeZone(zone: string) {
        zoneError = null;
        await runAction((id) => setNodeZone(id, zone), "Failed to set zone");
        if (!actionError) zoneDialog?.close();
        zoneError = actionError;
    }

    async function removeFromCluster() {
        const rotation =
            node?.role === "master"
                ? " The removed master still knows the cluster secrets. Afterwards run sudo csfx-secrets-rotate on the master that holds the OpenBao recovery keys."
                : "";
        await runAction(
            async (id) => {
                await removeNode(id);
                await goto("/nodes");
            },
            "Failed to remove node",
            `Remove ${node?.name} from the cluster? Its certificate is revoked and it must join again to return.${rotation}`,
            false,
        );
    }

    const actions: NodeActions = {
        rename: () => {
            renameError = null;
            renameDialog?.open();
        },
        setZone: () => {
            zoneError = null;
            zoneDialog?.open();
        },
        startMaintenance: () => {
            maintenanceError = null;
            maintenanceDialog?.open();
        },
        endMaintenance: () => runAction(clearNodeMaintenance, "Failed to clear maintenance"),
        reboot: () => runAction(rebootNode, "Failed to reboot node", `Reboot ${node?.name}? This will restart the host and briefly disconnect all workloads on it.`),
        cordon: () => runAction(cordonNode, "Failed to cordon node"),
        uncordon: () => runAction(uncordonNode, "Failed to uncordon node"),
        drain: () => runAction(drainNode, "Failed to drain node", `Drain ${node?.name}? All workloads will be rescheduled to other nodes and this node will stop receiving new ones.`),
        remove: removeFromCluster,
        powerOff: () => runAction(powerOffNode, "Failed to power off node", `Power off ${node?.name}? The host will shut down and stop all workloads on it.`),
    };

    $effect(() => {
        if (!auth.user) return;
        untrack(() => {
            loadNode();
            loadAlerts();
            loadWorkloads();
            live.start();
        });
        const timer = setInterval(() => (now = Date.now()), MAINTENANCE_TICK_MS);
        return () => {
            live.stop();
            clearInterval(timer);
        };
    });

    $effect(() => {
        if (activeTab === "storage" && auth.user) loadDisks();
    });

    $effect(() => {
        breadcrumb.set(node?.name ?? null);
        return () => breadcrumb.set(null);
    });
</script>

{#snippet metricsPending()}
    {#if live.error}
        <ErrorState title="No live metrics" message="{node?.name} has not reported metrics yet. {live.error}." />
    {:else}
        <div class="db-skeleton sv-skeleton" aria-hidden="true"></div>
    {/if}
{/snippet}

<div class="db-content">
    {#if loading}
        <div class="db-skeleton sv-skeleton" aria-hidden="true"></div>
    {:else if error || !node}
        <ErrorState title="Could not load node" message={error ?? "Node not found"} />
    {:else}
        <NodeDetailHeader
            {node}
            uptimeSeconds={live.metrics?.uptime_seconds ?? null}
            {maintenanceRemaining}
            {inMaintenance}
            busy={actionBusy}
            {actions}
        >
            <PageTabs {tabs} active={activeTab} label="Node sections" onselect={(id) => (activeTab = id)} />
        </NodeDetailHeader>

        {#if actionError}<p class="cx-hint cx-hint--error">{actionError}</p>{/if}

        {#if activeTab === "summary"}
            <NodeSummaryTab {node} metrics={live.metrics} history={live.history} {openAlerts} {alertsLoading} workloadCount={workloads.length} onviewalerts={() => (activeTab = "alerts")} />
        {:else if activeTab === "hardware"}
            {#if live.metrics}
                <NodeHardwareTab {node} metrics={live.metrics} />
            {:else}
                {@render metricsPending()}
            {/if}
        {:else if activeTab === "storage"}
            <NodeStorageTab hostname={node.name} {disks} loading={disksLoading} error={disksError} />
        {:else if activeTab === "workloads"}
            <NodeWorkloadsTab hostname={node.name} {workloads} loading={workloadsLoading} error={workloadsError} />
        {:else if activeTab === "network"}
            {#if live.metrics}
                <NodeNetworkTab {node} metrics={live.metrics} history={live.history} />
            {:else}
                {@render metricsPending()}
            {/if}
        {:else}
            <NodeAlertsTab {alerts} loading={alertsLoading} error={alertsError} onresolve={resolveAlert} />
        {/if}
    {/if}
</div>

<NodeTextDialog
    bind:this={renameDialog}
    title="Rename node"
    subtitle="The name is shown in the dashboard. The hostname of the machine stays unchanged."
    label="Name"
    hint="Letters, digits and hyphens, up to 63 characters."
    pattern={NAME_PATTERN}
    current={node?.name ?? ""}
    busy={actionBusy}
    error={renameError}
    onsubmit={rename}
/>
<NodeTextDialog
    bind:this={zoneDialog}
    title="Set zone"
    subtitle="New replicas are spread across zones. Running workloads are not moved."
    label="Zone"
    hint={ZONE_HINT}
    pattern={ZONE_PATTERN}
    current={node?.zone ?? ""}
    busy={actionBusy}
    error={zoneError}
    onsubmit={changeZone}
/>
<NodeMaintenanceDialog bind:this={maintenanceDialog} busy={actionBusy} error={maintenanceError} onsubmit={startMaintenance} />
