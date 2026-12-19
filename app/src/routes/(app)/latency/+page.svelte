<script lang="ts">
    import { page } from "$app/state";
    import { auth } from "$lib/auth/store.svelte";
    import { getLatencyOverview, type EndpointLatency, type LatencyOverview } from "$lib/api/telemetry";
    import ErrorState from "$lib/components/design-system/error-state.svelte";
    import SummaryStrip, { type SummaryItem } from "$lib/components/design-system/summary-strip.svelte";
    import { hideBreadcrumb } from "$lib/components/shell/breadcrumb.svelte";
    import EndpointTable from "$lib/components/telemetry/endpoint-table.svelte";
    import EndpointTraces from "$lib/components/telemetry/endpoint-traces.svelte";
    import LatencyChart from "$lib/components/telemetry/latency-chart.svelte";
    import TelemetryFilterPanel from "$lib/components/telemetry/telemetry-filter-panel.svelte";
    import { formatPercent } from "$lib/utils/format";
    import { DEFAULT_RANGE, rangeStart } from "$lib/utils/logs";
    import { endpointKey, errorRate, formatDuration } from "$lib/utils/telemetry";

    const REFRESH_INTERVAL_MS = 15_000;
    const PERCENT = 100;
    const NARROW_RANGES = ["1H", "1D"];

    let range = $state(DEFAULT_RANGE);
    let groupId = $state(page.url.searchParams.get("resource_group_id") ?? "");
    let service = $state("");
    let searchText = $state("");
    let overview = $state<LatencyOverview | null>(null);
    let loading = $state(true);
    let refreshing = $state(false);
    let error = $state<string | null>(null);
    let selected = $state<EndpointLatency | null>(null);

    hideBreadcrumb();

    const selectedKey = $derived(selected ? endpointKey(selected) : null);

    const totals = $derived.by(() => {
        const endpoints = overview?.endpoints ?? [];
        const requests = endpoints.reduce((sum, endpoint) => sum + endpoint.requests, 0);
        const errors = endpoints.reduce((sum, endpoint) => sum + endpoint.errors, 0);
        const latest = overview?.series.at(-1);
        return { requests, errors, latest };
    });
    const summary = $derived<SummaryItem[]>([
        { label: "Requests", value: totals.requests.toLocaleString(), detail: "in range" },
        { label: "p50", value: totals.latest ? formatDuration(totals.latest.p50_ms) : "-", detail: "latest" },
        { label: "p95", value: totals.latest ? formatDuration(totals.latest.p95_ms) : "-", detail: "latest" },
        { label: "p99", value: totals.latest ? formatDuration(totals.latest.p99_ms) : "-", detail: "latest" },
        { label: "Error rate", value: formatPercent(errorRate(totals.errors, totals.requests) * PERCENT), detail: "5xx responses" },
    ]);

    async function load() {
        try {
            overview = await getLatencyOverview({
                resource_group_id: groupId || undefined,
                from: rangeStart(range),
                service: service || undefined,
                q: searchText || undefined,
            });
            error = null;
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to load latency";
        } finally {
            loading = false;
            refreshing = false;
        }
    }

    function refreshNow() {
        refreshing = true;
        load();
    }

    function clearFilters() {
        range = DEFAULT_RANGE;
        groupId = "";
        service = "";
        searchText = "";
    }

    $effect(() => {
        const timer = setInterval(load, REFRESH_INTERVAL_MS);
        return () => clearInterval(timer);
    });

    $effect(() => {
        auth.user;
        range;
        groupId;
        service;
        searchText;
        load();
    });
</script>

<div class="db-content db-rail-page">
    {#if error}<ErrorState message={error} onretry={refreshNow} />{/if}

    <SummaryStrip items={summary} label="Latency summary" />

    <div class="db-rail-layout">
        <TelemetryFilterPanel
            bind:range
            bind:groupId
            bind:service
            bind:searchText
            searchLabel="Search routes"
            services={overview?.services ?? []}
            {refreshing}
            onrefresh={refreshNow}
            onclear={clearFilters}
        />

        <div class="db-rail-stack">
            <div class="cx-surface"><LatencyChart points={overview?.series ?? []} wideRange={!NARROW_RANGES.includes(range)} /></div>
            {#if selected}<EndpointTraces endpoint={selected} {groupId} from={rangeStart(range)} onclose={() => (selected = null)} />{/if}
            <EndpointTable endpoints={overview?.endpoints ?? []} {groupId} {loading} {selectedKey} onselect={(endpoint) => (selected = endpoint)} />
        </div>
    </div>
</div>
