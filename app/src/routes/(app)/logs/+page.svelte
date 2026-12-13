<script lang="ts">
    import { onMount, onDestroy } from "svelte";
        import { page } from "$app/state";
    import { hideBreadcrumb } from "$lib/components/shell/breadcrumb.svelte";
    import { auth } from "$lib/auth/store.svelte";
    import {
        exportLogsCef,
        getLogsFacets,
        getLogsTrend,
        listLogs,
        type LogEntry,
        type LogsFacets,
        type LogsFilter,
        type LogsTrendPoint,
    } from "$lib/api/logs";
    import { listNodes, type Node } from "$lib/api/nodes";
    import { listUsers, type OrganizationUser } from "$lib/api/users";
    import { CUSTOM_RANGE, csv, DEFAULT_RANGE, rangeStart } from "$lib/utils/logs";
    import ErrorState from "$lib/components/design-system/error-state.svelte";
    import SummaryStrip, { type SummaryItem } from "$lib/components/design-system/summary-strip.svelte";
    import LogsFilterPanel from "$lib/components/logs/logs-filter-panel.svelte";
    import LogDetailPanel from "$lib/components/logs/log-detail-panel.svelte";
    import LogsTable from "$lib/components/logs/logs-table.svelte";
    import LogsTrend from "$lib/components/logs/logs-trend.svelte";

    type LogKind = "user" | "system";

    const REFRESH_INTERVAL_MS = 7000;
    const DEFAULT_PAGE_SIZE = 25;
    const initialNode = page.url.searchParams.get("node") ?? "";

    let kind = $state<LogKind>("system");
    let range = $state(DEFAULT_RANGE);
    let levels = $state<string[]>([]);
    let classifications = $state<string[]>([]);
    let services = $state<string[]>([]);
    let targetTypes = $state<string[]>([]);
    let actions = $state<string[]>([]);
    let agentId = $state(initialNode);
    let searchText = $state("");
    let fromTime = $state("");
    let toTime = $state("");

    let entries = $state<LogEntry[]>([]);
    let facets = $state<LogsFacets | null>(null);
    let trend = $state<LogsTrendPoint[]>([]);
    let total = $state(0);
    let pageSize = $state(DEFAULT_PAGE_SIZE);
    let offset = $state(0);
    let loading = $state(true);
    let refreshing = $state(false);
    let error = $state<string | null>(null);
    let refreshTimer: ReturnType<typeof setInterval> | null = null;

    let nodes = $state<Node[]>([]);
    let users = $state<OrganizationUser[]>([]);
    let selectedEntry = $state<LogEntry | null>(null);

    hideBreadcrumb();

    const nodeNames = $derived(new Map(nodes.map((node) => [node.id, node.name])));
    const userNames = $derived(new Map(users.map((user) => [user.id, user.username])));
    const summary = $derived<SummaryItem[]>(
        kind === "system"
            ? [
                  { label: "Events", value: total.toLocaleString(), detail: "matching" },
                  { label: "Services", value: facets?.services.length ?? 0, detail: "reporting" },
                  { label: "Categories", value: facets?.classifications.length ?? 0, detail: "in use" },
              ]
            : [
                  { label: "Events", value: total.toLocaleString(), detail: "matching" },
                  { label: "Resources", value: facets?.target_types.length ?? 0, detail: "touched" },
                  { label: "Actions", value: facets?.actions.length ?? 0, detail: "performed" },
              ],
    );

    function baseFilter(): LogsFilter {
        const custom = range === CUSTOM_RANGE;
        return {
            kind,
            level: csv(levels),
            classification: kind === "system" ? csv(classifications) : undefined,
            service: kind === "system" ? csv(services) : undefined,
            agent_id: kind === "system" ? agentId || undefined : undefined,
            target_type: kind === "user" ? csv(targetTypes) : undefined,
            action: kind === "user" ? csv(actions) : undefined,
            q: searchText || undefined,
            from: custom ? (fromTime ? new Date(fromTime).toISOString() : undefined) : rangeStart(range),
            to: custom && toTime ? new Date(toTime).toISOString() : undefined,
        };
    }

    async function load() {
        try {
            const filter = baseFilter();
            const [list, facetResult, trendResult] = await Promise.all([
                listLogs({ ...filter, limit: pageSize, offset }),
                getLogsFacets(filter),
                getLogsTrend(filter),
            ]);
            trend = trendResult;
            entries = list.entries;
            total = list.total;
            facets = facetResult;
            error = null;
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to load logs";
        } finally {
            loading = false;
            refreshing = false;
        }
    }

    async function loadDirectories() {
        const [nodeResult, userResult] = await Promise.allSettled([listNodes(), listUsers()]);
        if (nodeResult.status === "fulfilled") nodes = nodeResult.value;
        if (userResult.status === "fulfilled") users = userResult.value;
    }

    function refreshNow() {
        refreshing = true;
        load();
    }

    function clearFilters() {
        levels = [];
        classifications = [];
        services = [];
        targetTypes = [];
        actions = [];
        agentId = "";
        searchText = "";
        fromTime = "";
        toTime = "";
        range = DEFAULT_RANGE;
    }

    async function exportCef() {
        try {
            await exportLogsCef(baseFilter());
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to export logs";
        }
    }

    function nodeLabel(id: string | null): string {
        if (!id) return "-";
        return nodeNames.get(id) ?? id.slice(0, 8);
    }

    function actorLabel(id: string | null): string {
        if (!id) return "-";
        return userNames.get(id) ?? id.slice(0, 8);
    }

    onMount(() => {
        loadDirectories();
        refreshTimer = setInterval(load, REFRESH_INTERVAL_MS);
    });

    onDestroy(() => {
        if (refreshTimer) clearInterval(refreshTimer);
    });

    $effect(() => {
        auth.user;
        kind;
        range;
        levels;
        classifications;
        services;
        targetTypes;
        actions;
        agentId;
        searchText;
        fromTime;
        toTime;
        offset;
        pageSize;
        load();
    });

    $effect(() => {
        kind;
        range;
        levels;
        classifications;
        services;
        targetTypes;
        actions;
        agentId;
        searchText;
        fromTime;
        toTime;
        pageSize;
        offset = 0;
        selectedEntry = null;
    });
</script>

<div class="db-content db-rail-page">
    {#if error}<ErrorState message={error} onretry={refreshNow} />{/if}

    <SummaryStrip items={summary} label="Log counts" />

    <div class="db-rail-layout">
        <LogsFilterPanel
            bind:kind
            bind:range
            bind:levels
            bind:classifications
            bind:services
            bind:targetTypes
            bind:actions
            bind:agentId
            bind:fromTime
            bind:toTime
            bind:searchText
            {refreshing}
            {facets}
            {nodes}
            onclear={clearFilters}
            onrefresh={refreshNow}
            onexport={exportCef}
        />

        <div class="db-rail-body">
            <div class="db-rail-split" class:db-rail-split--single={!selectedEntry}>
                <div class="db-rail-stack">
                    <div class="cx-surface"><LogsTrend points={trend} /></div>
                    <LogsTable
                        {kind}
                        {entries}
                        selectedId={selectedEntry?.id ?? null}
                        {loading}
                        {offset}
                        {total}
                        {pageSize}
                        {nodeLabel}
                        {actorLabel}
                        onselect={(entry) => (selectedEntry = entry)}
                        onpage={(next) => (offset = next)}
                        onsize={(size) => (pageSize = size)}
                    />
                </div>

                {#if selectedEntry}
                    <LogDetailPanel entry={selectedEntry} {nodeLabel} {actorLabel} onclose={() => (selectedEntry = null)} />
                {/if}
            </div>
        </div>
    </div>
</div>
