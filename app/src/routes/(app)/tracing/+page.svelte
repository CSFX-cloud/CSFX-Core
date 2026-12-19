<script lang="ts">
    import { Timer, TriangleAlert } from "@lucide/svelte";
    import { page } from "$app/state";
    import { auth } from "$lib/auth/store.svelte";
    import { getTrace, listTraces, type TraceDetail, type TraceList, type TraceSummary } from "$lib/api/telemetry";
    import ErrorState from "$lib/components/design-system/error-state.svelte";
    import FilterSelect from "$lib/components/design-system/filter-select.svelte";
    import SummaryStrip, { type SummaryItem } from "$lib/components/design-system/summary-strip.svelte";
    import { hideBreadcrumb } from "$lib/components/shell/breadcrumb.svelte";
    import TelemetryFilterPanel from "$lib/components/telemetry/telemetry-filter-panel.svelte";
    import TraceView from "$lib/components/telemetry/trace-view.svelte";
    import TraceTable from "$lib/components/telemetry/trace-table.svelte";
    import { DEFAULT_RANGE, rangeStart } from "$lib/utils/logs";
    import { formatDuration } from "$lib/utils/telemetry";

    const REFRESH_INTERVAL_MS = 15_000;
    const DEFAULT_PAGE_SIZE = 25;
    const STATUS_OPTIONS = [{ value: "errors", label: "Errors only", tone: "danger" as const }];
    const DURATION_OPTIONS = [100, 300, 1000].map((ms) => ({ value: String(ms), label: `Slower than ${formatDuration(ms)}` }));

    let range = $state(DEFAULT_RANGE);
    let groupId = $state(page.url.searchParams.get("resource_group_id") ?? "");
    let service = $state(page.url.searchParams.get("service") ?? "");
    let searchText = $state(page.url.searchParams.get("q") ?? "");
    let status = $state("");
    let minDuration = $state("");
    let pageSize = $state(DEFAULT_PAGE_SIZE);
    let offset = $state(0);

    let list = $state<TraceList | null>(null);
    let loading = $state(true);
    let refreshing = $state(false);
    let error = $state<string | null>(null);
    let selected = $state<TraceSummary | null>(null);
    let detail = $state<TraceDetail | null>(null);
    let detailError = $state<string | null>(null);

    hideBreadcrumb();

    const summary = $derived<SummaryItem[]>([
        { label: "Traces", value: (list?.total ?? 0).toLocaleString(), detail: "matching" },
        { label: "Errors", value: (list?.error_count ?? 0).toLocaleString(), detail: "failed traces" },
        { label: "p95 duration", value: list ? formatDuration(list.p95_ms) : "-", detail: "end to end" },
        { label: "Services", value: list?.services.length ?? 0, detail: "reporting" },
    ]);

    async function load() {
        try {
            list = await listTraces({
                resource_group_id: groupId || undefined,
                from: rangeStart(range),
                service: service || undefined,
                q: searchText || undefined,
                errors_only: status === "errors" || undefined,
                min_duration_ms: minDuration ? Number(minDuration) : undefined,
                limit: pageSize,
                offset,
            });
            error = null;
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to load traces";
        } finally {
            loading = false;
            refreshing = false;
        }
    }

    async function loadDetail(traceId: string) {
        try {
            detail = await getTrace(traceId);
            detailError = null;
        } catch (e) {
            detailError = e instanceof Error ? e.message : "Failed to load trace";
        }
    }

    function select(trace: TraceSummary) {
        selected = trace;
        detail = null;
        loadDetail(trace.trace_id);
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
        status = "";
        minDuration = "";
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
        status;
        minDuration;
        offset;
        pageSize;
        load();
    });

    $effect(() => {
        range;
        groupId;
        service;
        searchText;
        status;
        minDuration;
        pageSize;
        offset = 0;
    });
</script>

<div class="db-content db-rail-page">
    {#if error}<ErrorState message={error} onretry={refreshNow} />{/if}

    <SummaryStrip items={summary} label="Trace summary" />

    <div class="db-rail-layout">
        <TelemetryFilterPanel
            bind:range
            bind:groupId
            bind:service
            bind:searchText
            searchLabel="Search traces"
            services={list?.services ?? []}
            {refreshing}
            onrefresh={refreshNow}
            onclear={clearFilters}
        >
            <FilterSelect block icon={TriangleAlert} label="Status" options={STATUS_OPTIONS} allLabel="All traces" bind:value={status} />
            <FilterSelect block icon={Timer} label="Duration" options={DURATION_OPTIONS} allLabel="Any duration" bind:value={minDuration} />
        </TelemetryFilterPanel>

        <div class="db-rail-stack">
            {#if selected}
                <TraceView trace={detail} error={detailError} onretry={() => selected && loadDetail(selected.trace_id)} onclose={() => (selected = null)} />
            {/if}
            <TraceTable
                traces={list?.traces ?? []}
                selectedId={selected?.trace_id ?? null}
                {loading}
                {offset}
                total={list?.total ?? 0}
                {pageSize}
                onselect={select}
                onpage={(next) => (offset = next)}
                onsize={(size) => (pageSize = size)}
            />
        </div>
    </div>
</div>
