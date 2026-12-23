<script lang="ts">
    import { untrack } from "svelte";
    import { createKubeconfig, deleteCluster, listClusters, updateClusterPools, type Cluster, type NodePool } from "$lib/api/kubernetes";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import DeleteDialog from "$lib/components/resource-group/delete-dialog.svelte";
    import GroupHeader from "$lib/components/resource-group/group-header.svelte";
    import NodeShell from "$lib/components/resource-group/kubernetes-node-shell.svelte";
    import Pods from "$lib/components/resource-group/kubernetes-pods.svelte";
    import { useResourceGroupState } from "$lib/components/resource-group/rg-state.svelte";
    import { breadcrumb } from "$lib/components/shell/breadcrumb.svelte";
    import { saveBlob } from "$lib/utils/download";
    import { isTransientStatus } from "$lib/utils/tone";

    const POLL_INTERVAL_MS = 5000;

    const rg = useResourceGroupState();

    let clusters = $state<Cluster[]>([]);
    let loading = $state(true);
    let error = $state<string | null>(null);
    let deleteDialog = $state<DeleteDialog | null>(null);
    let shellNodeId = $state<string | null>(null);

    async function load() {
        try {
            clusters = await listClusters(rg.rgId);
            error = null;
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to load clusters";
        } finally {
            loading = false;
        }
    }

    async function scale(cluster: Cluster, pool: NodePool, count: number) {
        const pools = cluster.pools.map((item) => (item.name === pool.name ? { ...item, count } : item));
        try {
            await updateClusterPools(rg.rgId, cluster.id, pools);
            await load();
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to scale the pool";
        }
    }

    async function downloadKubeconfig(cluster: Cluster) {
        try {
            const { kubeconfig } = await createKubeconfig(rg.rgId, cluster.id);
            saveBlob(new Blob([kubeconfig], { type: "application/json" }), `${cluster.name}.kubeconfig`);
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to create the kubeconfig";
        }
    }

    function confirmDelete(cluster: Cluster) {
        deleteDialog?.open({
            title: "Delete Kubernetes cluster",
            name: cluster.name,
            requireStop: false,
            load: async () => ({
                entries: cluster.nodes.map((node) => ({ type: "Node", name: node.name, status: node.status })),
                dependencies: ["Node disks, the service address and the join token are deleted too"],
                running: [],
                vmCount: 0,
                volumeCount: cluster.nodes.length,
            }),
            run: async () => {
                await deleteCluster(rg.rgId, cluster.id);
                await load();
            },
        });
    }

    $effect(() => {
        untrack(load);
    });

    $effect(() => {
        if (!clusters.some((cluster) => isTransientStatus(cluster.status))) return;
        const timer = setInterval(load, POLL_INTERVAL_MS);
        return () => clearInterval(timer);
    });

    $effect(() => {
        breadcrumb.set(rg.group ? `${rg.group.name} / Kubernetes` : null);
        return () => breadcrumb.set(null);
    });
</script>

<GroupHeader />

<div class="db-content">
    {#if error}<p class="cx-hint cx-hint--error">{error}</p>{/if}
    {#if loading}
        <div class="db-skeleton sv-skeleton" aria-hidden="true"></div>
    {:else if clusters.length === 0}
        <p class="cx-hint">No clusters yet. <a href="/resource-groups/{rg.rgId}/add/kubernetes">Create one.</a></p>
    {/if}
    {#each clusters as cluster (cluster.id)}
        <section class="cx-panel" aria-label={cluster.name}>
            <h2>{cluster.name} <StatusIndicator status={cluster.status} title={cluster.status_reason ?? undefined} /></h2>
            <p class="cx-soft">{cluster.mode} · {cluster.version} · {cluster.endpoint ?? "no endpoint yet"}</p>
            <p class="cx-hint">
                {cluster.mode === "managed"
                    ? "Managed: CSFX creates missing nodes again and scales the pools. You run the workloads."
                    : "Unmanaged: CSFX created the nodes once. You operate the cluster through kubeconfig and node shells."}
                The endpoint is reachable from the resource group network and its VPN only.
            </p>
            {#each cluster.mode === "managed" ? cluster.pools : [] as pool (pool.name)}
                <div class="cx-field">
                    <label class="cx-label" for="{cluster.id}-{pool.name}">Nodes in pool {pool.name}</label>
                    <input
                        class="cx-input"
                        id="{cluster.id}-{pool.name}"
                        type="number"
                        min="0"
                        max="32"
                        value={pool.count}
                        disabled={cluster.status === "deleting"}
                        onchange={(event) => scale(cluster, pool, event.currentTarget.valueAsNumber)}
                    />
                </div>
            {/each}
            <div class="db-scroll">
                <table class="cx-table cx-data-table">
                    <thead><tr><th>Node</th><th>Status</th>{#if cluster.mode === "unmanaged"}<th>Shell</th>{/if}</tr></thead>
                    <tbody>
                        {#each cluster.nodes as node (node.name)}
                            <tr>
                                <td class="cx-mono">{node.name}</td>
                                <td><StatusIndicator status={node.status} /></td>
                                {#if cluster.mode === "unmanaged"}
                                    <td>
                                        <button
                                            class="cx-btn cx-btn--ghost cx-btn--sm"
                                            type="button"
                                            disabled={node.status !== "running"}
                                            aria-expanded={shellNodeId === node.id}
                                            onclick={() => (shellNodeId = shellNodeId === node.id ? null : node.id)}
                                        >
                                            {shellNodeId === node.id ? "Close shell" : "Open shell"}
                                        </button>
                                    </td>
                                {/if}
                            </tr>
                        {/each}
                    </tbody>
                </table>
            </div>
            {#each cluster.nodes.filter((node) => node.id === shellNodeId) as node (node.id)}
                <NodeShell groupId={rg.rgId} clusterId={cluster.id} {node} />
            {/each}
            {#if cluster.mode === "managed" && cluster.status === "running"}
                <Pods groupId={rg.rgId} clusterId={cluster.id} />
            {/if}
            <button class="cx-btn cx-btn--secondary cx-btn--sm" type="button" disabled={cluster.status !== "running"} onclick={() => downloadKubeconfig(cluster)}>
                Download kubeconfig
            </button>
            <button class="cx-btn cx-btn--secondary cx-btn--sm" type="button" disabled={cluster.status === "deleting"} onclick={() => confirmDelete(cluster)}>
                Delete cluster
            </button>
        </section>
    {/each}
</div>

<DeleteDialog bind:this={deleteDialog} />
