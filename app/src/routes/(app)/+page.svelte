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
    import { navCounts } from "$lib/components/shell/nav-counts.svelte";
    import { notifications } from "$lib/components/shell/notifications.svelte";
    import { poll, type PollTask } from "$lib/polling/poller";
    import { clusterUptimePercent, toUsageSample } from "$lib/utils/cluster-metrics";
    import { alertTitle } from "$lib/utils/dashboard";
    import { Plus } from "@lucide/svelte";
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

    let stats = $state<ClusterStats | null>(null);
    let usageHistory = $state<UsageHistoryPoint[]>([]);
    let usageRange = $state<UsageRange>("1h");
    let uptimePercent = $state<number | null>(null);
    let nodes = $state<Node[]>([]);
    let loading = $state(true);
    let failures = $state<Record<string, string>>({});

    const error = $derived(Object.values(failures)[0] ?? null);
    const latestUsage = $derived(stats ? toUsageSample(stats) : null);
    const serviceCounts = $derived({ vms: navCounts.vms, containers: navCounts.containers, volumes: navCounts.volumes, buckets: navCounts.buckets, total: navCounts.resources });
    const nodeTotal = $derived(stats?.node_count ?? nodes.length);
    const nodesOnline = $derived(stats?.online_count ?? nodes.filter((node) => node.status.toLowerCase() === "online").length);
    const openEvents = $derived(notifications.open);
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
            return true;
        } catch (e) {
            failures[source] = e instanceof Error ? e.message : `Failed to load ${source}`;
            return false;
        }
    }

    const refreshLive = () =>
        guarded("stats", async () => {
            stats = await getClusterStats();
        });
    const refreshNodes = () => guarded("nodes", async () => (nodes = await listNodes()));
    const refreshEvents = () => guarded("events", notifications.load);
    const refreshCounts = () => guarded("resources", navCounts.load);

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
        const tasks: PollTask[] = [
            [refreshLive, LIVE_INTERVAL_MS],
            [refreshNodes, SERVICES_INTERVAL_MS],
            [refreshCounts, SERVICES_INTERVAL_MS],
            [refreshEvents, SERVICES_INTERVAL_MS],
            [refreshUptime, UPTIME_INTERVAL_MS],
            [refreshUsage, USAGE_INTERVAL_MS],
        ];
        untrack(() => {
            Promise.allSettled([refreshNodes(), refreshCounts(), refreshEvents()]).then(() => (loading = false));
            refreshLive();
            refreshUptime();
        });
        return poll(...tasks);
    });

    $effect(() => {
        if (!auth.user) return;
        void usageRange;
        untrack(refreshUsage);
    });
</script>

<div class="db-content">
    <PageHeader title={`Welcome back${auth.user ? `, ${auth.user.username}` : ""}`} description="Your cluster at a glance.">
        {#snippet actions()}
            {#if !loading}<HealthPill items={attention} onclick={() => goto("/notifications")} />{/if}
            <a class="cx-btn cx-btn--primary cx-btn--sm" href="/resource-groups">
                <Plus class="cx-i" aria-hidden="true" />
                Create
            </a>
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
            <AlertsPanel events={notifications.recent} now={Date.now()} {loading} />
        </div>
    </div>
</div>
