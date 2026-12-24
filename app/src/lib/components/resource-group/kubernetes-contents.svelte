<script lang="ts">
    import type { ClusterContents } from "$lib/api/kubernetes";

    let { contents, view }: { contents: ClusterContents; view: "pods" | "services" } = $props();
</script>

<div class="db-scroll">
    <table class="cx-table cx-data-table">
        {#if view === "pods"}
            <thead><tr><th>Namespace</th><th>Pod</th><th>Ready</th><th>Phase</th><th>Node</th></tr></thead>
            <tbody>
                {#each contents.pods as pod (`${pod.namespace}/${pod.name}`)}
                    <tr>
                        <td>{pod.namespace}</td>
                        <td class="cx-mono">{pod.name}</td>
                        <td>{pod.ready}/{pod.containers}</td>
                        <td>{pod.phase}</td>
                        <td class="cx-mono">{pod.node}</td>
                    </tr>
                {/each}
            </tbody>
        {:else}
            <thead><tr><th>Namespace</th><th>Service</th><th>Type</th><th>Cluster IP</th><th>Ports</th></tr></thead>
            <tbody>
                {#each contents.services as service (`${service.namespace}/${service.name}`)}
                    <tr>
                        <td>{service.namespace}</td>
                        <td class="cx-mono">{service.name}</td>
                        <td>{service.kind}</td>
                        <td class="cx-mono">{service.cluster_ip}</td>
                        <td class="cx-mono">{service.ports}</td>
                    </tr>
                {/each}
            </tbody>
        {/if}
    </table>
</div>
