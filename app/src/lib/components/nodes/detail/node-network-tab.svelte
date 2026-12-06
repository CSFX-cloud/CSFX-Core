<script lang="ts">
    import type { Node, NodeMetricsLatest } from "$lib/api/nodes";
    import SummaryStrip, { type SummaryItem } from "$lib/components/design-system/summary-strip.svelte";
    import TrafficChart from "$lib/components/nodes/detail/traffic-chart.svelte";
    import type { HistoryPoint } from "$lib/components/nodes/detail/node-live.svelte";
    import { formatBytes, formatRate } from "$lib/utils/format";

    type Props = { node: Node; metrics: NodeMetricsLatest; history: HistoryPoint[] };

    let { node, metrics, history }: Props = $props();

    const latest = $derived(history.length ? history[history.length - 1] : null);
    const peak = $derived(Math.max(0, ...history.map((point) => point.rxBps + point.txBps)));
    const summary = $derived<SummaryItem[]>([
        { label: "IP address", value: node.ip_address ?? "—", detail: "", mono: true },
        { label: "Receive", value: formatRate(latest?.rxBps ?? 0), detail: "now" },
        { label: "Transmit", value: formatRate(latest?.txBps ?? 0), detail: "now" },
        { label: "Peak", value: formatRate(peak), detail: "in + out" },
        { label: "Total", value: formatBytes(metrics.network_rx_bytes), detail: `in · ${formatBytes(metrics.network_tx_bytes)} out` },
    ]);
</script>

<div class="cx-sections">
    <SummaryStrip items={summary} label="Network" />
    <section class="cx-section" aria-labelledby="nd-nw-traffic">
        <div class="cx-section__head">
            <div>
                <h2 id="nd-nw-traffic">Traffic</h2>
                <p>Primary interface, live</p>
            </div>
        </div>
        <div class="cx-surface"><TrafficChart points={history} height={220} /></div>
    </section>
</div>
