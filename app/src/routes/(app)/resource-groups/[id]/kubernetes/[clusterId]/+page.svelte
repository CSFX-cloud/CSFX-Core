<script lang="ts">
    import { untrack } from "svelte";
    import { Download, Trash2 } from "@lucide/svelte";
    import { goto } from "$app/navigation";
    import { page } from "$app/state";
    import { createKubeconfig, deleteCluster, getCluster, getClusterContents, updateClusterPools, type Cluster, type ClusterContents, type NodePool } from "$lib/api/kubernetes";
    import type { UsageHistoryPoint } from "$lib/api/nodes";
    import { listResourceGroupWorkloads, type Workload } from "$lib/api/resource-groups";
    import { auth } from "$lib/auth/store.svelte";
    import PageHeader from "$lib/components/design-system/page-header.svelte";
    import PageTabs from "$lib/components/design-system/page-tabs.svelte";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import DeleteDialog from "$lib/components/resource-group/delete-dialog.svelte";
    import Contents from "$lib/components/resource-group/kubernetes-contents.svelte";
    import NodeShell from "$lib/components/resource-group/kubernetes-node-shell.svelte";
    import Overview from "$lib/components/resource-group/kubernetes-overview.svelte";
    import { useResourceGroupState } from "$lib/components/resource-group/rg-state.svelte";
    import { breadcrumb } from "$lib/components/shell/breadcrumb.svelte";
    import { totalUsage } from "$lib/utils/cluster-usage";
    import { saveBlob } from "$lib/utils/download";

    type Tab = "overview" | "nodes" | "pods" | "services" | "shell";

    const POLL_INTERVAL_MS = 10000;
    const SAMPLE_CAPACITY = 60;

    const rg = useResourceGroupState();
    const clusterId = page.params.clusterId ?? "";

    let cluster = $state<Cluster | null>(null);
    let contents = $state<ClusterContents | null>(null);
    let contentsError = $state<string | null>(null);
    let machines = $state<Workload[]>([]);
    let history = $state<UsageHistoryPoint[]>([]);
    let error = $state<string | null>(null);
    let tab = $state<Tab>("overview");
    let shellNodeId = $state<string | null>(null);
    let deleteDialog = $state<DeleteDialog | null>(null);
    let loading = false;

    const managed = $derived(cluster?.mode === "managed");
    const tabs = $derived<{ id: Tab; label: string; count?: number }[]>([
        { id: "overview", label: "Overview" },
        { id: "nodes", label: "Nodes", count: cluster?.nodes.length },
        ...(managed
            ? [
                  { id: "pods" as Tab, label: "Pods", count: contents?.pods.length },
                  { id: "services" as Tab, label: "Services", count: contents?.services.length },
              ]
            : []),
        { id: "shell", label: "Shell" },
    ]);
    const shellNode = $derived(
        cluster?.nodes.find((node) => node.id === shellNodeId) ?? cluster?.nodes.find((node) => node.status === "running") ?? null,
    );

    async function loadContents() {
        try {
            contents = await getClusterContents(rg.rgId, clusterId);
            contentsError = null;
        } catch (e) {
            contentsError = e instanceof Error ? e.message : "Failed to read the cluster";
        }
    }

    async function loadMachines() {
        const workloads = await listResourceGroupWorkloads(rg.rgId);
        machines = workloads.filter((workload) => workload.managed_service_id === clusterId);
        const { cpuPercent, memoryBytes, memoryCapacity } = totalUsage(machines);
        if (cpuPercent === null || memoryBytes === null) return;
        const point = { bucket: new Date().toISOString(), cpu: cpuPercent, memory: (memoryBytes / memoryCapacity) * 100, disk: 0, rx_bps: 0, tx_bps: 0 };
        history = [...history, point].slice(-SAMPLE_CAPACITY);
    }

    async function load() {
        if (loading) return;
        loading = true;
        try {
            cluster = await getCluster(rg.rgId, clusterId);
            error = null;
            await loadMachines();
            if (cluster.mode === "managed" && cluster.status === "running") await loadContents();
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to load the cluster";
        } finally {
            loading = false;
        }
    }

    async function scale(pool: NodePool, count: number) {
        if (!cluster) return;
        const pools = cluster.pools.map((item) => (item.name === pool.name ? { ...item, count } : item));
        try {
            await updateClusterPools(rg.rgId, clusterId, pools);
            await load();
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to scale the pool";
        }
    }

    async function downloadKubeconfig(name: string) {
        try {
            const { kubeconfig } = await createKubeconfig(rg.rgId, clusterId);
            saveBlob(new Blob([kubeconfig], { type: "application/json" }), `${name}.kubeconfig`);
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to create the kubeconfig";
        }
    }

    function confirmDelete(target: Cluster) {
        deleteDialog?.open({
            title: "Delete Kubernetes cluster",
            name: target.name,
            requireStop: false,
            load: async () => ({
                entries: target.nodes.map((node) => ({ type: "Node", name: node.name, status: node.status })),
                dependencies: ["Node disks, the service address and the join token are deleted too"],
                running: [],
                vmCount: 0,
                volumeCount: target.nodes.length,
            }),
            run: async () => {
                await deleteCluster(rg.rgId, clusterId);
                await rg.load();
                await goto(`/resource-groups/${rg.rgId}`);
            },
        });
    }

    $effect(() => {
        if (!auth.user) return;
        untrack(load);
        const timer = setInterval(load, POLL_INTERVAL_MS);
        return () => clearInterval(timer);
    });

    $effect(() => {
        breadcrumb.set(cluster?.name ?? clusterId.slice(0, 8));
        return () => breadcrumb.set(null);
    });
</script>

<div class="db-content">
    {#if error}<p class="cx-hint cx-hint--error">{error}</p>{/if}
    {#if !cluster}
        <div class="db-skeleton sv-skeleton" aria-hidden="true"></div>
    {:else}
        {@const current = cluster}
        <PageHeader kind="Kubernetes cluster" title={current.name} description="RKE2 {current.version}, {current.mode}">
            {#snippet actions()}
                <StatusIndicator status={current.status} title={current.status_reason ?? undefined} />
                <button class="cx-btn cx-btn--secondary cx-btn--sm" type="button" disabled={current.status !== "running"} onclick={() => downloadKubeconfig(current.name)}>
                    <Download class="cx-i" aria-hidden="true" />
                    Kubeconfig
                </button>
                <button class="cx-btn cx-btn--secondary cx-btn--sm" type="button" disabled={current.status === "deleting"} onclick={() => confirmDelete(current)}>
                    <Trash2 class="cx-i" aria-hidden="true" />
                    Delete
                </button>
            {/snippet}
            <PageTabs {tabs} active={tab} label="Cluster sections" onselect={(id) => (tab = id)} />
        </PageHeader>

        {#if tab === "overview"}
            {#if current.status_reason}<p class="cx-hint">{current.status_reason}</p>{/if}
            <Overview cluster={current} {machines} {contents} {history} />
            {#each managed ? current.pools : [] as pool (pool.name)}
                <div class="cx-field">
                    <label class="cx-label" for="pool-{pool.name}">Nodes in pool {pool.name}</label>
                    <input class="cx-input" id="pool-{pool.name}" type="number" min="0" max="32" value={pool.count} disabled={current.status === "deleting"} onchange={(event) => scale(pool, event.currentTarget.valueAsNumber)} />
                </div>
            {/each}
        {:else if tab === "nodes"}
            <div class="db-scroll">
                <table class="cx-table cx-data-table">
                    <thead><tr><th>Node</th><th>Machine</th>{#if managed}<th>Kubernetes</th>{/if}</tr></thead>
                    <tbody>
                        {#each current.nodes as node (node.id)}
                            {@const kube = contents?.nodes.find((item) => item.name === node.name)}
                            <tr>
                                <td class="cx-mono">{node.name}</td>
                                <td><StatusIndicator status={node.status} /></td>
                                {#if managed}<td>{kube ? `${kube.ready ? "Ready" : "NotReady"} ${kube.version}` : "no answer yet"}</td>{/if}
                            </tr>
                        {/each}
                    </tbody>
                </table>
            </div>
        {:else if tab === "shell"}
            {#if shellNode}
                <div class="cx-field">
                    <label class="cx-label" for="shell-node">Node</label>
                    <select class="cx-input" id="shell-node" value={shellNode.id} onchange={(event) => (shellNodeId = event.currentTarget.value)}>
                        {#each current.nodes.filter((node) => node.status === "running") as node (node.id)}<option value={node.id}>{node.name}</option>{/each}
                    </select>
                    <p class="cx-hint">Try <span class="cx-mono">kubectl get pods -A</span> on a server node. kubectl appears once RKE2 has unpacked, a few minutes after the node starts.</p>
                </div>
                {#key shellNode.id}
                    <NodeShell groupId={rg.rgId} {clusterId} node={shellNode} />
                {/key}
            {:else}
                <p class="cx-hint">No node is running.</p>
            {/if}
        {:else if contents}
            <Contents {contents} view={tab} />
        {:else}
            <p class="cx-hint">{contentsError ?? "Waiting for the Kubernetes API."}</p>
        {/if}
    {/if}
</div>

<DeleteDialog bind:this={deleteDialog} />
