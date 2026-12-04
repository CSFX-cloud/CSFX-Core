<script lang="ts">
    import type { AlertEvent } from "$lib/api/events";
    import { getUsageHistory, type Node, type NodeMetricsLatest, type UsageHistoryPoint, type UsageRange } from "$lib/api/nodes";
    import { auth } from "$lib/auth/store.svelte";
    import UsageChart from "$lib/components/dashboard/usage-chart.svelte";
    import TrafficChart from "$lib/components/nodes/detail/traffic-chart.svelte";
    import type { HistoryPoint } from "$lib/components/nodes/detail/node-live.svelte";
    import AlertsPanel from "$lib/components/dashboard/alerts-panel.svelte";
    import CopyableId from "$lib/components/design-system/copyable-id.svelte";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import SummaryStrip, { type SummaryItem } from "$lib/components/design-system/summary-strip.svelte";
    import { chartCeiling, USAGE_SERIES } from "$lib/utils/dashboard";
    import { statusLabel } from "$lib/utils/tone";
    import { formatBytes, formatCapacity, formatPercent, formatRate } from "$lib/utils/format";
    import { formatHeartbeat } from "$lib/utils/nodes";
    import { resolvedPercent } from "$lib/utils/node-detail";

    const RANGES: { value: UsageRange; label: string }[] = [
        { value: "1h", label: "1H" },
        { value: "24h", label: "24H" },
        { value: "7d", label: "7D" },
    ];
    const TRAFFIC_RANGES: { value: TrafficRange; label: string }[] = [{ value: "live", label: "LIVE" }, ...RANGES];
    const USAGE_INTERVAL_MS = 30000;
    const PERCENT = 100;

    type TrafficRange = "live" | UsageRange;

    type Props = {
        node: Node;
        metrics: NodeMetricsLatest | null;
        history: HistoryPoint[];
        openAlerts: AlertEvent[];
        alertsLoading: boolean;
        workloadCount: number;
        onviewalerts: () => void;
    };

    let { node, metrics, history, openAlerts, alertsLoading, workloadCount, onviewalerts }: Props = $props();

    let range = $state<UsageRange>("1h");
    let usageHistory = $state<UsageHistoryPoint[]>([]);
    let trafficRange = $state<TrafficRange>("live");
    let trafficHistory = $state<UsageHistoryPoint[]>([]);

    const cpu = $derived(metrics?.cpu_usage_percent ?? null);
    const memory = $derived(resolvedPercent(metrics?.memory_usage_percent, metrics?.memory_used_bytes, metrics?.memory_total_bytes));
    const disk = $derived(resolvedPercent(metrics?.disk_usage_percent, metrics?.disk_used_bytes, metrics?.disk_total_bytes));
    const ceiling = $derived(chartCeiling(usageHistory, ["cpu", "memory"]));
    const lastUsage = $derived(usageHistory.length ? usageHistory[usageHistory.length - 1] : null);
    const rates = $derived(history.length ? history[history.length - 1] : null);
    const share = (percent: number | null) => (percent === null ? null : percent / PERCENT);

    const summary = $derived<SummaryItem[]>([
        { label: "CPU", value: formatPercent(cpu), detail: `· ${metrics?.cpu_cores ?? "-"} cores`, usage: share(cpu) },
        { label: "Memory", value: formatPercent(memory), detail: `· ${formatCapacity(metrics?.memory_used_bytes)} of ${formatCapacity(metrics?.memory_total_bytes)}`, usage: share(memory) },
        { label: "Disk", value: formatPercent(disk), detail: `· of ${formatCapacity(metrics?.disk_total_bytes)}`, usage: share(disk) },
        { label: "Network", value: formatRate(rates?.rxBps ?? 0), detail: `in · ${formatRate(rates?.txBps ?? 0)} out` },
        { label: "Workloads", value: workloadCount, detail: "scheduled" },
    ]);

    $effect(() => {
        const selected = range;
        if (!auth.user) return;
        const load = async () => {
            const points = await getUsageHistory(selected, node.id).catch(() => []);
            if (selected === range) usageHistory = points;
        };
        load();
        const timer = setInterval(load, USAGE_INTERVAL_MS);
        return () => clearInterval(timer);
    });

    $effect(() => {
        const selected = trafficRange;
        if (selected === "live" || !auth.user) return;
        const load = async () => {
            const points = await getUsageHistory(selected, node.id).catch(() => []);
            if (selected === trafficRange) trafficHistory = points;
        };
        load();
        const timer = setInterval(load, USAGE_INTERVAL_MS);
        return () => clearInterval(timer);
    });

    const trafficPoints = $derived(
        trafficRange === "live" ? history : trafficHistory.map((point) => ({ rxBps: point.rx_bps, txBps: point.tx_bps })),
    );

    const details = $derived([
        { label: "OS", value: `${node.os_type} ${node.os_version}`, mono: false },
        { label: "Architecture", value: node.architecture, mono: true },
        { label: "Role", value: statusLabel(node.role), mono: false },
        { label: "Agent", value: `v${node.agent_version}`, mono: true },
        { label: "Registered", value: formatHeartbeat(node.registered_at), mono: true },
        { label: "Last heartbeat", value: formatHeartbeat(node.last_heartbeat), mono: true },
    ]);
</script>

{#snippet rangeTabs(options: { value: string; label: string }[], selected: string, label: string, onselect: (value: string) => void)}
    <div class="cx-segmented" role="group" aria-label={label}>
        {#each options as entry (entry.value)}
            <button type="button" aria-pressed={entry.value === selected} onclick={() => onselect(entry.value)}>{entry.label}</button>
        {/each}
    </div>
{/snippet}

<div class="cx-sections">
    <SummaryStrip items={summary} label="Current usage" />

    <div class="nd-grid">
        <div class="nd-col">
            <section class="cx-section" aria-labelledby="nd-usage">
                <div class="cx-section__head">
                    <div>
                        <h2 id="nd-usage">Usage history</h2>
                        <p>CPU and memory on this node</p>
                    </div>
                    {@render rangeTabs(RANGES, range, "Time range", (value) => (range = value as UsageRange))}
                </div>
                <div class="cx-surface">
                    <div class="db-legend">
                        {#each USAGE_SERIES as series (series.key)}
                            <span><i style="background: {series.color}"></i>{series.label} {formatPercent(lastUsage?.[series.key])}</span>
                        {/each}
                    </div>
                    <UsageChart history={usageHistory} {range} yMax={ceiling} label="CPU and memory usage of this node over the selected range" />
                </div>
            </section>

            <section class="cx-section" aria-labelledby="nd-net">
                <div class="cx-section__head">
                    <div>
                        <h2 id="nd-net">Network traffic</h2>
                        <p>Receive and transmit · {formatBytes(metrics?.network_rx_bytes)} in, {formatBytes(metrics?.network_tx_bytes)} out in total</p>
                    </div>
                    {@render rangeTabs(TRAFFIC_RANGES, trafficRange, "Traffic time range", (value) => (trafficRange = value as TrafficRange))}
                </div>
                <div class="cx-surface"><TrafficChart points={trafficPoints} /></div>
            </section>
        </div>

        <div class="nd-col">
            <AlertsPanel events={openAlerts} now={Date.now()} loading={alertsLoading} title="Open alerts" subtitle="{openAlerts.length} open on this node" onviewall={onviewalerts} />

            <section class="cx-section" aria-labelledby="nd-details">
                <div class="cx-section__head"><div><h2 id="nd-details">Details</h2></div></div>
                <dl class="nd-kv cx-surface">
                    <div><dt>ID</dt><dd><CopyableId id={node.id} short /></dd></div>
                    {#each details as detail (detail.label)}
                        <div><dt>{detail.label}</dt><dd class:mono={detail.mono}>{detail.value}</dd></div>
                    {/each}
                </dl>
            </section>
        </div>
    </div>
</div>
