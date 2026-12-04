<script lang="ts">
    import { untrack } from "svelte";
    import { goto } from "$app/navigation";
    import { auth } from "$lib/auth/store.svelte";
    import {
        getClusterStats,
        getHealthHistory,
        getUsageHistory,
        listNodes,
        type ClusterStats,
        type Node,
        type UsageHistoryPoint,
        type UsageRange,
    } from "$lib/api/nodes";
    import { listEvents, type AlertEvent } from "$lib/api/events";
    import {
        listBuckets,
        listVolumes,
        listWorkloads,
        type Bucket,
        type Volume,
        type Workload,
    } from "$lib/api/resource-groups";
    import { clusterUptimePercent, toUsageSample } from "$lib/utils/cluster-metrics";
    import { alertTitle, countServices } from "$lib/utils/dashboard";
    import { formatUtcTime } from "$lib/utils/format";
    import { LayoutDashboard, Plus } from "@lucide/svelte";
    import AlertsPanel from "$lib/components/dashboard/alerts-panel.svelte";
    import ServersPanel from "$lib/components/dashboard/servers-panel.svelte";
    import ServicesPanel from "$lib/components/dashboard/services-panel.svelte";
    import UsagePanel from "$lib/components/dashboard/usage-panel.svelte";
    import ErrorState from "$lib/components/design-system/error-state.svelte";
    import HealthPill from "$lib/components/design-system/health-pill.svelte";
    import PageHeader from "$lib/components/design-system/page-header.svelte";
    import SummaryStrip, { type SummaryItem } from "$lib/components/design-system/summary-strip.svelte";

    const LIVE_INTERVAL_MS = 5000;
    const SERVICES_INTERVAL_MS = 10000;
    const UPTIME_INTERVAL_MS = 60000;
    const USAGE_INTERVAL_MS = 30000;
    const ICON_SIZE = 24;

    let stats = $state<ClusterStats | null>(null);
    let usageHistory = $state<UsageHistoryPoint[]>([]);
    let usageRange = $state<UsageRange>("1h");
    let uptimePercent = $state<number | null>(null);
    let nodes = $state<Node[]>([]);
    let workloads = $state<Workload[]>([]);
    let volumes = $state<Volume[]>([]);
    let buckets = $state<Bucket[]>([]);
    let events = $state<AlertEvent[]>([]);
    let loading = $state(true);
    let failures = $state<Record<string, string>>({});
    let updatedAt = $state(new Date());

    const error = $derived(Object.values(failures)[0] ?? null);
    const latestUsage = $derived(stats ? toUsageSample(stats) : null);
    const serviceCounts = $derived(countServices(workloads, volumes, buckets));
    const nodeTotal = $derived(stats?.node_count ?? nodes.length);
    const nodesOnline = $derived(stats?.online_count ?? nodes.filter((node) => node.status.toLowerCase() === "online").length);
    const openEvents = $derived(events.filter((event) => event.status === "open"));
    const hasCritical = $derived(openEvents.some((event) => event.severity === "critical"));
    const attention = $derived(openEvents.map((event) => ({ name: alertTitle(event), tone: event.severity === "critical" ? ("danger" as const) : ("warning" as const) })));
    const pending = (value: string) => (loading ? "—" : value);
    const summary = $derived<SummaryItem[]>([
        { label: "Servers", value: pending(String(nodesOnline)), detail: `of ${nodeTotal} online`, usage: nodeTotal > 0 ? nodesOnline / nodeTotal : null },
        { label: "Uptime", value: uptimePercent !== null ? `${uptimePercent.toFixed(1)}%` : "—", detail: "last 7 days" },
        { label: "Services", value: pending(String(serviceCounts.total)), detail: "VMs, containers, volumes, buckets" },
        { label: "Open alerts", value: pending(String(openEvents.length)), detail: hasCritical ? "· critical" : openEvents.length > 0 ? "· warning" : "· all clear" },
    ]);

    async function guarded(source: string, task: () => Promise<unknown>) {
        try {
            await task();
            delete failures[source];
        } catch (e) {
            failures[source] = e instanceof Error ? e.message : `Failed to load ${source}`;
        }
    }

    const refreshLive = () =>
        guarded("stats", async () => {
            stats = await getClusterStats();
            updatedAt = new Date();
        });
    const refreshNodes = () => guarded("nodes", async () => (nodes = await listNodes()));
    const refreshEvents = () => guarded("events", async () => (events = await listEvents()));

    const refreshWorkloads = () => guarded("workloads", async () => (workloads = await listWorkloads()));
    const refreshVolumes = () => guarded("volumes", async () => (volumes = await listVolumes()));
    const refreshBuckets = () => guarded("buckets", async () => (buckets = await listBuckets()));

    const refreshUptime = () =>
        guarded("uptime", async () => {
            const weekly = await getHealthHistory("7d");
            uptimePercent = clusterUptimePercent(weekly, stats?.node_count ?? nodes.length);
        });

    const refreshUsage = () =>
        guarded("usage", async () => {
            const range = usageRange;
            const history = await getUsageHistory(range);
            if (range === usageRange) usageHistory = history;
        });

    $effect(() => {
        if (!auth.user) return;
        const tasks: [() => Promise<void>, number][] = [
            [refreshLive, LIVE_INTERVAL_MS],
            [refreshNodes, SERVICES_INTERVAL_MS],
            [refreshWorkloads, SERVICES_INTERVAL_MS],
            [refreshVolumes, SERVICES_INTERVAL_MS],
            [refreshBuckets, SERVICES_INTERVAL_MS],
            [refreshEvents, SERVICES_INTERVAL_MS],
            [refreshUptime, UPTIME_INTERVAL_MS],
        ];
        untrack(() => {
            Promise.allSettled([refreshNodes(), refreshWorkloads(), refreshVolumes(), refreshBuckets(), refreshEvents()]).then(() => (loading = false));
            refreshLive();
            refreshUptime();
        });
        const timers = tasks.map(([task, interval]) => setInterval(task, interval));
        return () => timers.forEach(clearInterval);
    });

    $effect(() => {
        if (!auth.user) return;
        void usageRange;
        untrack(refreshUsage);
        const timer = setInterval(refreshUsage, USAGE_INTERVAL_MS);
        return () => clearInterval(timer);
    });
</script>

<div class="db-content">
    <PageHeader kind="Home" title="Overview" description={`Welcome back${auth.user ? `, ${auth.user.username}` : ""}. Your cluster at a glance.`}>
        {#snippet icon()}<LayoutDashboard size={ICON_SIZE} strokeWidth={1.5} />{/snippet}
        {#snippet actions()}
            <a class="cx-btn cx-btn--primary cx-btn--sm" href="/resource-groups">
                <Plus class="cx-i" aria-hidden="true" />
                Create
            </a>
        {/snippet}
        {#snippet meta()}
            {#if !loading}
                <HealthPill items={attention} onclick={() => goto("/notifications")} />
                <span>Updated <b>{formatUtcTime(updatedAt)}</b> UTC</span>
            {/if}
        {/snippet}
    </PageHeader>

    {#if error}<ErrorState message={error} onretry={refreshLive} />{/if}

    <SummaryStrip items={summary} label="Key figures" />

    <div class="db-grid">
        <div class="db-col">
            <UsagePanel history={usageHistory} latest={latestUsage} range={usageRange} onrange={(range) => (usageRange = range)} />
            <ServersPanel {nodes} metrics={stats?.nodes ?? []} {loading} />
        </div>
        <div class="db-col">
            <ServicesPanel counts={serviceCounts} {loading} />
            <AlertsPanel {events} now={Date.now()} {loading} />
        </div>
    </div>
</div>
