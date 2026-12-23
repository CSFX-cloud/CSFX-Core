<script lang="ts">
    import { onMount } from "svelte";
    import { getClusterContents, type KubeNode, type KubePod } from "$lib/api/kubernetes";

    let { groupId, clusterId }: { groupId: string; clusterId: string } = $props();

    const POLL_INTERVAL_MS = 15000;

    let nodes = $state<KubeNode[]>([]);
    let pods = $state<KubePod[]>([]);
    let error = $state<string | null>(null);
    let loading = false;

    async function load() {
        if (loading) return;
        loading = true;
        try {
            ({ nodes, pods } = await getClusterContents(groupId, clusterId));
            error = null;
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to load pods";
        } finally {
            loading = false;
        }
    }

    onMount(() => {
        load();
        const timer = setInterval(load, POLL_INTERVAL_MS);
        return () => clearInterval(timer);
    });
</script>

{#if error}<p class="cx-hint">{error}</p>{/if}
{#if nodes.length > 0}
    <p class="cx-soft">
        {#each nodes as node (node.name)}<span class="cx-mono">{node.name}: {node.ready ? "Ready" : "NotReady"} {node.version} </span>{/each}
    </p>
    <div class="db-scroll">
        <table class="cx-table cx-data-table">
            <thead><tr><th>Namespace</th><th>Pod</th><th>Ready</th><th>Phase</th><th>Node</th></tr></thead>
            <tbody>
                {#each pods as pod (`${pod.namespace}/${pod.name}`)}
                    <tr>
                        <td>{pod.namespace}</td>
                        <td class="cx-mono">{pod.name}</td>
                        <td>{pod.ready}/{pod.containers}</td>
                        <td>{pod.phase}</td>
                        <td class="cx-mono">{pod.node}</td>
                    </tr>
                {/each}
            </tbody>
        </table>
    </div>
{/if}
