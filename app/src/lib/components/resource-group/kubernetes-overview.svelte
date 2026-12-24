<script lang="ts">
    import type { UsageHistoryPoint } from "$lib/api/nodes";
    import type { Cluster, ClusterContents } from "$lib/api/kubernetes";
    import type { Workload } from "$lib/api/resource-groups";
    import UsageChart from "$lib/components/dashboard/usage-chart.svelte";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import SummaryStrip, { type SummaryItem } from "$lib/components/design-system/summary-strip.svelte";
    import { machineUsage, totalUsage } from "$lib/utils/cluster-usage";
    import { chartCeiling, USAGE_SERIES } from "$lib/utils/dashboard";
    import { formatBytes, formatPercent } from "$lib/utils/format";

    type Props = { cluster: Cluster; machines: Workload[]; contents: ClusterContents | null; history: UsageHistoryPoint[] };

    let { cluster, machines, contents, history }: Props = $props();

    const usage = $derived(totalUsage(machines));
    const latest = $derived(history.length ? history[history.length - 1] : null);

    const kubernetesItems = $derived<SummaryItem[]>(
        cluster.mode === "managed"
            ? [
                  { label: "Pods", value: contents ? contents.pods.filter((pod) => pod.phase === "Running").length : "-", detail: contents ? `running of ${contents.pods.length}` : "waiting for the API" },
                  { label: "Services", value: contents?.services.length ?? "-", detail: "" },
              ]
            : [],
    );

    const items = $derived<SummaryItem[]>([
        { label: "Nodes", value: cluster.nodes.filter((node) => node.status === "running").length, detail: `running of ${cluster.nodes.length}` },
        ...kubernetesItems,
        { label: "CPU", value: formatPercent(usage.cpuPercent), detail: `of ${usage.cores} vCPU`, usage: usage.cpuPercent === null ? null : usage.cpuPercent / 100 },
        { label: "Memory", value: formatBytes(usage.memoryBytes), detail: `of ${formatBytes(usage.memoryCapacity)}`, usage: usage.memoryBytes === null ? null : usage.memoryBytes / usage.memoryCapacity },
    ]);
</script>

<div class="cx-sections">
    <SummaryStrip {items} label="Cluster usage" />
    <section class="cx-section" aria-labelledby="cluster-history">
        <div class="cx-section__head">
            <div>
                <h2 id="cluster-history">Performance</h2>
                <p>CPU and memory of all nodes against what they requested</p>
            </div>
            {#if history.length >= 2}
                <div class="db-legend">
                    {#each USAGE_SERIES as series (series.key)}
                        <span><i style="background: {series.color}"></i>{series.label} {formatPercent(latest?.[series.key])}</span>
                    {/each}
                </div>
            {/if}
        </div>
        <div class="cx-surface">
            {#if history.length < 2}
                <p class="cx-hint" style="padding: 32px 0; text-align: center">Collecting samples.</p>
            {:else}
                <UsageChart {history} range="1h" yMax={chartCeiling(history, ["cpu", "memory"])} label="CPU and memory of this cluster" />
            {/if}
        </div>
    </section>
    <section class="cx-section" aria-labelledby="cluster-nodes">
        <div class="cx-section__head"><h2 id="cluster-nodes">Nodes</h2></div>
        <div class="db-scroll">
            <table class="cx-table cx-data-table">
                <thead><tr><th>Node</th><th>Status</th><th>CPU</th><th>Memory</th></tr></thead>
                <tbody>
                    {#each machines as machine (machine.id)}
                        {@const own = machineUsage(machine)}
                        <tr>
                            <td class="cx-mono">{machine.name}</td>
                            <td><StatusIndicator status={machine.status} /></td>
                            <td>{formatPercent(own.cpuPercent)}</td>
                            <td>{formatBytes(own.memoryBytes)} of {formatBytes(own.memoryCapacity)}</td>
                        </tr>
                    {/each}
                </tbody>
            </table>
        </div>
    </section>
    <section class="cx-section" aria-labelledby="cluster-details">
        <div class="cx-section__head"><h2 id="cluster-details">Details</h2></div>
        <dl class="cx-summary" style="--cx-cols: 4">
            <div><dt>API endpoint</dt><dd><span class="cx-summary__mono">{cluster.endpoint ?? "-"}</span> <small>resource group network and VPN</small></dd></div>
            <div><dt>Version</dt><dd>RKE2 {cluster.version}</dd></div>
            <div><dt>Mode</dt><dd>{cluster.mode === "managed" ? "Managed" : "Unmanaged"}</dd></div>
            <div><dt>Control plane</dt><dd>{cluster.control_plane} <small>{cluster.control_plane === 1 ? "server" : "servers"}</small></dd></div>
        </dl>
    </section>
</div>
