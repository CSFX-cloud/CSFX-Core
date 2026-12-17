<script lang="ts">
    import { untrack } from "svelte";
    import { SvelteFlow, Background, Controls, type Node, type Edge } from "@xyflow/svelte";
    import "@xyflow/svelte/dist/style.css";
    import { poll } from "$lib/polling/poller";
    import { theme } from "$lib/utils/theme.svelte";
    import { auth } from "$lib/auth/store.svelte";
    import { hideBreadcrumb } from "$lib/components/shell/breadcrumb.svelte";
    import { getTopology, type Topology } from "$lib/api/topology";
    import {
        layoutTopology,
        resourceGroupColors,
        type TopologyVisibility,
    } from "$lib/utils/topology-layout";
    import AgentNode from "$lib/components/monitoring/agent-node.svelte";
    import CompactNode from "$lib/components/monitoring/compact-node.svelte";
    import JunctionNode from "$lib/components/monitoring/junction-node.svelte";
    import { collapsed } from "$lib/components/monitoring/topology-collapse.svelte";
    import TrafficEdge from "$lib/components/monitoring/traffic-edge.svelte";
    import TierLabel from "$lib/components/monitoring/tier-label.svelte";
    import TopologySidebar from "$lib/components/monitoring/topology-sidebar.svelte";
    import TopologyDrawer from "$lib/components/monitoring/topology-drawer.svelte";
    import RefreshCwIcon from "@lucide/svelte/icons/refresh-cw";

    const REFRESH_INTERVAL_MS = 7000;
    const LIVE_INTERVAL_MS = 2000;
    const NODE_TYPES = {
        cluster: CompactNode,
        internet: CompactNode,
        unassigned: CompactNode,
        agent: AgentNode,
        workload: CompactNode,
        volume: CompactNode,
        tier: TierLabel,
        junction: JunctionNode,
    };
    const STRUCTURE_TYPES = ["cluster", "internet", "unassigned", "tier", "junction"];

    const EDGE_TYPES = { traffic: TrafficEdge };

    let topology = $state<Topology | null>(null);
    let nodes = $state.raw<Node[]>([]);
    let edges = $state.raw<Edge[]>([]);
    let error = $state<string | null>(null);
    let refreshing = $state(false);

    let showWorkloads = $state(true);
    let showVolumes = $state(false);
    let showTraffic = $state(false);
    let hoverRole = $state("");
    let highlightedGroup = $state("");
    let query = $state("");
    let nodeStatus = $state("");
    let nodeRoles = $state<string[]>([]);
    let workloadTypes = $state<string[]>([]);
    let workloadStatuses = $state<string[]>([]);

    hideBreadcrumb();

    let structureKey = "";

    let selectedNode = $state<Node | null>(null);

    const visibility = $derived<TopologyVisibility>({
        workloads: showWorkloads,
        volumes: showVolumes,
        workloadTypes,
        workloadStatuses,
        nodeStatus,
        nodeRoles,
        collapsedAgents: [...collapsed.agents],
        collapsedRoles: [...collapsed.roles],
        traffic: showTraffic,
    });
    const groups = $derived.by(() => {
        const entries = topology?.nodes ?? [];
        return entries
            .filter((node) => node.kind === "resource_group")
            .map((node) => ({
                id: node.data.id as string,
                name: node.label,
                color: node.data.color as string,
                count: entries.filter((entry) => entry.kind === "workload" && entry.data.resource_group_id === node.data.id).length,
            }));
    });
    const groupColors = $derived(topology ? resourceGroupColors(topology) : new Map());
    const groupNames = $derived(new Map(groups.map((group) => [group.id, group.name])));
    const workloadStatusList = $derived(
        [...new Set((topology?.nodes ?? []).filter((node) => node.kind === "workload").map((node) => String(node.data.status)))].sort(),
    );
    const counts = $derived({
        nodes: nodes.filter((node) => node.type === "agent").length,
        workloads: nodes.filter((node) => node.type === "workload").length,
        volumes: nodes.filter((node) => node.type === "volume").length,
    });

    async function load() {
        try {
            topology = await getTopology();
            error = null;
            return true;
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to load topology";
            return false;
        } finally {
            refreshing = false;
        }
    }

    function refreshNow() {
        refreshing = true;
        load();
    }

    function matchesQuery(node: Node): boolean {
        const needle = query.trim().toLowerCase();
        if (!needle || STRUCTURE_TYPES.includes(node.type ?? "")) return true;
        return [node.data.label, node.data.image, node.data.ip_address].some((value) => String(value ?? "").toLowerCase().includes(needle));
    }

    function dimmed(node: Node): boolean {
        if (!matchesQuery(node)) return true;
        return Boolean(highlightedGroup) && node.type === "workload" && node.data.resource_group_id !== highlightedGroup;
    }

    function highlighted(node: Node): boolean {
        if (!hoverRole || node.type !== "agent") return false;
        return hoverRole === "cluster" || node.data.role === hoverRole;
    }

    function nodeClass(node: Node): string {
        return [dimmed(node) ? "opacity-30" : "", highlighted(node) ? "tp-hl" : ""].filter(Boolean).join(" ");
    }

    function onNodeHover({ node }: { node: Node }) {
        if (node.type === "tier") hoverRole = String(node.data.role);
        else if (node.type === "cluster") hoverRole = "cluster";
    }

    function resetFilters() {
        query = "";
        showWorkloads = true;
        showVolumes = false;
        showTraffic = false;
        highlightedGroup = "";
        nodeStatus = "";
        nodeRoles = [];
        workloadTypes = [];
        workloadStatuses = [];
    }

    function structureOf(result: { nodes: Node[]; edges: Edge[] }): string {
        return [...result.nodes.map((node) => node.id), ...result.edges.map((edge) => edge.id)].join("|");
    }

    function refreshData(fresh: Node[]) {
        const byId = new Map(fresh.map((node) => [node.id, node]));
        nodes = nodes.map((node) => {
            const next = byId.get(node.id);
            return next ? { ...node, data: next.data, class: nodeClass(next) } : node;
        });
    }

    function applyLayout() {
        if (!topology) return;
        const result = layoutTopology(topology, visibility);
        const key = structureOf(result);
        if (key === structureKey) {
            refreshData(result.nodes);
            edges = result.edges;
            return;
        }
        structureKey = key;
        nodes = result.nodes.map((node) => ({ ...node, class: nodeClass(node) }));
        edges = result.edges;
    }

    function onNodeClick({ node }: { node: Node }) {
        if (node.type !== "unassigned" && STRUCTURE_TYPES.includes(node.type ?? "")) return;
        selectedNode = node;
    }

    $effect(() => {
        return poll([load, showTraffic ? LIVE_INTERVAL_MS : REFRESH_INTERVAL_MS]);
    });

    $effect(() => {
        auth.user;
        load();
    });

    $effect(() => {
        topology;
        visibility;
        highlightedGroup;
        query;
        hoverRole;
        untrack(applyLayout);
    });
</script>


<div class="tp-main">
    <TopologySidebar
        bind:query
        bind:showWorkloads
        bind:showVolumes
        bind:showTraffic
        bind:nodeStatus
        bind:nodeRoles
        bind:workloadTypes
        bind:workloadStatuses
        bind:highlightedGroup
        {groups}
        statuses={workloadStatusList}
        {counts}
        onreset={resetFilters}
    />

    <section class="tp-canvas" aria-label="Cluster map">
        <div class="tp-tools">
            <button class="cx-icon-btn cx-icon-btn--sm" type="button" title="Refresh" aria-label="Refresh" disabled={refreshing} onclick={refreshNow}>
                <RefreshCwIcon class="cx-i {refreshing ? 'db-spin' : ''}" />
            </button>
        </div>
        {#if error}<p class="cx-hint cx-hint--error tp-error">{error}</p>{/if}
        {#if nodes.length > 0}
            <SvelteFlow
                bind:nodes
                bind:edges
                nodeTypes={NODE_TYPES}
                edgeTypes={EDGE_TYPES}
                colorMode={theme.resolved}
                fitView
                nodesConnectable={false}
                nodesDraggable={false}
                deleteKey={null}
                minZoom={0.2}
                proOptions={{ hideAttribution: true }}
                onnodeclick={onNodeClick}
                onnodepointerenter={onNodeHover}
                onnodepointerleave={() => (hoverRole = "")}
            >
                <Background gap={22} size={1.3} />
                <Controls showLock={false} />
            </SvelteFlow>
        {/if}
        <div class="tp-legend" aria-hidden="true">
            <span><i style="background: var(--success)"></i>Online</span>
            <span><i style="background: var(--danger)"></i>Offline</span>
        </div>
    </section>
</div>

<TopologyDrawer node={selectedNode} {groupNames} onclose={() => (selectedNode = null)} />

<style>
    :global(.svelte-flow__handle) {
        opacity: 0;
    }
</style>
