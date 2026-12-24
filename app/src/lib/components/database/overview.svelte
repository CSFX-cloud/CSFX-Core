<script lang="ts">
    import type { UsageHistoryPoint } from "$lib/api/nodes";
    import type { DatabaseStatus, ManagedDatabase } from "$lib/api/databases";
    import type { Workload } from "$lib/api/resource-groups";
    import ChartPanel from "$lib/components/database/chart-panel.svelte";
    import CopyableId from "$lib/components/design-system/copyable-id.svelte";
    import SummaryStrip, { type SummaryItem } from "$lib/components/design-system/summary-strip.svelte";
    import { totalUsage } from "$lib/utils/cluster-usage";
    import { chartCeiling, roundCeiling, USAGE_SERIES } from "$lib/utils/dashboard";
    import { formatCount, formatMilliseconds, lastBackup, type LoadPoint } from "$lib/utils/databases";
    import { formatAge, formatBytes, formatPercent } from "$lib/utils/format";

    type Props = { database: ManagedDatabase; status: DatabaseStatus | null; machines: Workload[]; history: UsageHistoryPoint[]; load: LoadPoint[] };

    const ROW_SERIES = [
        { key: "reads", label: "Read", color: "var(--chart-rx)", fillOpacity: 0.25 },
        { key: "writes", label: "Written", color: "var(--chart-tx)", fillOpacity: 0.35 },
    ] as const;
    const LATENCY_SERIES = [{ key: "latency", label: "Average", color: "var(--warning)", fillOpacity: 0.2 }] as const;

    let { database, status, machines, history, load }: Props = $props();

    const usage = $derived(totalUsage(machines));
    const backup = $derived(lastBackup(status));
    const ceiling = (keys: ("reads" | "writes" | "latency")[]) => roundCeiling(Math.max(...load.flatMap((point) => keys.map((key) => point[key]))));
    const items = $derived<SummaryItem[]>([
        { label: "Leader", value: status?.leader ?? "-", detail: database.tier === "ha" ? `${database.replicas} replicas` : "single node", mono: true },
        { label: "Data", value: formatBytes(status?.database?.database_bytes), detail: `of ${database.disk_gb} GB disk` },
        {
            label: "Last backup",
            value: backup ? formatAge(backup.finished_at) : "-",
            detail: database.backup_retention_days > 0 ? `kept ${database.backup_retention_days} days` : "backups are off",
        },
        { label: "CPU", value: formatPercent(usage.cpuPercent), detail: `of ${usage.cores} vCPU`, usage: usage.cpuPercent === null ? null : usage.cpuPercent / 100 },
        {
            label: "Memory",
            value: formatBytes(usage.memoryBytes),
            detail: `of ${formatBytes(usage.memoryCapacity)}`,
            usage: usage.memoryBytes === null ? null : usage.memoryBytes / usage.memoryCapacity,
        },
    ]);
</script>

<div class="cx-sections">
    <SummaryStrip {items} label="Database summary" />
    <section class="cx-section" aria-labelledby="database-endpoints">
        <div class="cx-section__head">
            <div>
                <h2 id="database-endpoints">Endpoints</h2>
                <p>Reachable from this resource group and its VPN. They stay the same when the leader changes.</p>
            </div>
        </div>
        <div class="db-scroll">
            <table class="cx-table cx-data-table">
                <thead><tr><th>Use</th><th>Address</th><th>Goes to</th></tr></thead>
                <tbody>
                    <tr>
                        <td>Read and write</td>
                        <td class="cx-mono">{#if database.host}<CopyableId id="{database.host}:{database.primary_port}" label="Copy read and write address" />{:else}-{/if}</td>
                        <td>Leader{database.pooler ? ", pooled by PgBouncer in transaction mode" : ""}</td>
                    </tr>
                    <tr>
                        <td>Read only</td>
                        <td class="cx-mono">{#if database.host}<CopyableId id="{database.host}:{database.replica_port}" label="Copy read only address" />{:else}-{/if}</td>
                        <td>{database.replicas > 0 ? "Healthy replicas in turn, the leader if none is healthy" : "The single node"}</td>
                    </tr>
                </tbody>
            </table>
        </div>
    </section>
    <div class="dbs-charts">
        <ChartPanel title="CPU and memory" description="All nodes" points={history} series={USAGE_SERIES} yMax={chartCeiling(history, ["cpu", "memory"])} format={formatPercent} />
        <ChartPanel title="Reads and writes" description="Rows per second on the leader" points={load} series={ROW_SERIES} yMax={ceiling(["reads", "writes"])} format={formatCount} />
        <ChartPanel
            title="Query latency"
            description="Average, {formatCount(load.at(-1)?.queries ?? 0)} queries per second"
            points={load}
            series={LATENCY_SERIES}
            yMax={ceiling(["latency"])}
            format={formatMilliseconds}
        />
    </div>
</div>
