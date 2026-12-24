<script lang="ts">
    import { untrack } from "svelte";
    import { Trash2 } from "@lucide/svelte";
    import { goto } from "$app/navigation";
    import { page } from "$app/state";
    import {
        getDatabase,
        getDatabaseInsights,
        getDatabaseSchema,
        getDatabaseStatus,
        type DatabaseInsights,
        type DatabaseSchema,
        type DatabaseStatus,
        type ManagedDatabase,
    } from "$lib/api/databases";
    import type { UsageHistoryPoint } from "$lib/api/nodes";
    import { listResourceGroupWorkloads, type Workload } from "$lib/api/resource-groups";
    import { auth } from "$lib/auth/store.svelte";
    import Backups from "$lib/components/database/backups.svelte";
    import Connect from "$lib/components/database/connect.svelte";
    import DeleteDatabaseDialog from "$lib/components/database/delete-database-dialog.svelte";
    import Overview from "$lib/components/database/overview.svelte";
    import Performance from "$lib/components/database/performance.svelte";
    import Replication from "$lib/components/database/replication.svelte";
    import Scaling from "$lib/components/database/scaling.svelte";
    import SqlEditor from "$lib/components/database/sql-editor.svelte";
    import SchemaGraph from "$lib/components/database/schema-graph.svelte";
    import Tables from "$lib/components/database/tables.svelte";
    import PageHeader from "$lib/components/design-system/page-header.svelte";
    import PageTabs from "$lib/components/design-system/page-tabs.svelte";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import { useResourceGroupState } from "$lib/components/resource-group/rg-state.svelte";
    import ServiceIcon from "$lib/components/shell/service-icon.svelte";
    import { breadcrumb } from "$lib/components/shell/breadcrumb.svelte";
    import { usagePoint } from "$lib/utils/cluster-usage";
    import { loadPoint, type LoadPoint, type LoadSample } from "$lib/utils/databases";

    type Tab = "overview" | "tables" | "sql" | "graph" | "replication" | "backups" | "performance" | "connect" | "scaling";

    const POLL_INTERVAL_MS = 10000;
    const FIRST_SAMPLES_MS = [2000, 4000, 6000];
    const SAMPLE_CAPACITY = 60;
    const LIVE_STATUSES = new Set(["running", "degraded", "updating"]);

    const rg = useResourceGroupState();
    const databaseId = page.params.databaseId ?? "";

    let database = $state<ManagedDatabase | null>(null);
    let status = $state<DatabaseStatus | null>(null);
    let schema = $state.raw<DatabaseSchema | null>(null);
    let insights = $state.raw<DatabaseInsights | null>(null);
    let machines = $state<Workload[]>([]);
    let history = $state<UsageHistoryPoint[]>([]);
    let loadHistory = $state.raw<LoadPoint[]>([]);
    let error = $state<string | null>(null);
    let liveError = $state<string | null>(null);
    let tab = $state<Tab>("overview");
    let sql = $state("");
    let selectedTable = $state<number | null>(null);
    let deleteDialog = $state<DeleteDatabaseDialog | null>(null);
    let loading = false;
    let lastSample: LoadSample | null = null;

    const live = $derived(database !== null && LIVE_STATUSES.has(database.status));
    const tabs = $derived<{ id: Tab; label: string; count?: number }[]>([
        { id: "overview", label: "Overview" },
        { id: "tables", label: "Tables", count: schema?.tables.length },
        { id: "sql", label: "SQL editor" },
        { id: "graph", label: "Schema graph" },
        { id: "replication", label: "Replication" },
        { id: "backups", label: "Backups", count: status?.backups?.items.length },
        { id: "performance", label: "Performance" },
        { id: "connect", label: "Connect" },
        { id: "scaling", label: "Scaling" },
    ]);

    async function loadMachines() {
        const workloads = await listResourceGroupWorkloads(rg.rgId);
        machines = workloads.filter((workload) => workload.managed_service_id === databaseId);
        const point = usagePoint(machines);
        if (point) history = [...history, point].slice(-SAMPLE_CAPACITY);
    }

    function recordLoad(current: DatabaseStatus) {
        if (!current.database) return;
        const sample = { at: Date.now(), leader: current.leader, counters: current.database.load };
        const point = lastSample && loadPoint(lastSample, sample);
        if (point) loadHistory = [...loadHistory, point].slice(-SAMPLE_CAPACITY);
        lastSample = sample;
    }

    async function loadLive() {
        try {
            status = await getDatabaseStatus(rg.rgId, databaseId);
            recordLoad(status);
            if (tab === "tables" || tab === "graph") schema ??= await getDatabaseSchema(rg.rgId, databaseId);
            if (tab === "performance") insights = await getDatabaseInsights(rg.rgId, databaseId);
            liveError = null;
        } catch (e) {
            liveError = e instanceof Error ? e.message : "Failed to read the database";
        }
    }

    async function load() {
        if (loading) return;
        loading = true;
        try {
            database = await getDatabase(rg.rgId, databaseId);
            error = null;
            await loadMachines();
            if (live) await loadLive();
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to load the database";
        } finally {
            loading = false;
        }
    }

    async function select(next: Tab) {
        tab = next;
        schema = null;
        if (live) await loadLive();
    }

    function openTable(tableId: number) {
        selectedTable = tableId;
        tab = "tables";
    }

    function queryTable(statement: string) {
        sql = statement;
        tab = "sql";
    }

    async function leave() {
        await rg.load();
        await goto(`/resource-groups/${rg.rgId}`);
    }

    $effect(() => {
        if (!auth.user) return;
        untrack(load);
        const timer = setInterval(load, POLL_INTERVAL_MS);
        const first = FIRST_SAMPLES_MS.map((delay) => setTimeout(load, delay));
        return () => {
            clearInterval(timer);
            first.forEach(clearTimeout);
        };
    });

    $effect(() => {
        breadcrumb.set(database?.name ?? databaseId.slice(0, 8));
        return () => breadcrumb.set(null);
    });
</script>

{#snippet waiting()}
    <p class="cx-hint">{liveError ?? (live ? "Reading the database." : "Available once the database is running.")}</p>
{/snippet}

<div class="db-content">
    {#if error}<p class="cx-hint cx-hint--error">{error}</p>{/if}
    {#if !database}
        <div class="db-skeleton sv-skeleton" aria-hidden="true"></div>
    {:else}
        {@const current = database}
        <PageHeader kind="PostgreSQL database" title={current.name} description="PostgreSQL {current.version}, {current.tier === 'ha' ? 'highly available' : 'single node'}">
            {#snippet icon()}<ServiceIcon name="sql-database" plain />{/snippet}
            {#snippet actions()}
                <StatusIndicator status={current.status} title={current.status_reason ?? undefined} />
                <button class="cx-btn cx-btn--secondary cx-btn--sm" type="button" disabled={current.status === "deleting"} onclick={() => deleteDialog?.open()}>
                    <Trash2 class="cx-i" aria-hidden="true" />
                    Delete
                </button>
            {/snippet}
            <PageTabs {tabs} active={tab} label="Database sections" onselect={select} />
        </PageHeader>
        {#if current.status_reason}<p class="cx-hint">{current.status_reason}</p>{/if}

        {#if tab === "overview"}
            <Overview database={current} {status} {machines} {history} load={loadHistory} />
        {:else if tab === "backups"}
            <Backups groupId={rg.rgId} database={current} {status} onchanged={load} />
        {:else if tab === "connect"}
            <Connect groupId={rg.rgId} database={current} />
        {:else if tab === "scaling"}
            <Scaling groupId={rg.rgId} database={current} onchanged={load} />
        {:else if tab === "tables" && schema}
            <Tables groupId={rg.rgId} {databaseId} {schema} selectedId={selectedTable} onselect={openTable} onquery={queryTable} />
        {:else if tab === "sql" && live}
            <SqlEditor groupId={rg.rgId} {databaseId} bind:sql />
        {:else if tab === "graph" && schema}
            <SchemaGraph {schema} onselect={openTable} />
        {:else if tab === "replication" && status}
            <Replication groupId={rg.rgId} database={current} {status} onchanged={load} />
        {:else if tab === "performance" && insights}
            <Performance {insights} />
        {:else}
            {@render waiting()}
        {/if}
        <DeleteDatabaseDialog bind:this={deleteDialog} groupId={rg.rgId} database={current} ondeleted={leave} />
    {/if}
</div>
