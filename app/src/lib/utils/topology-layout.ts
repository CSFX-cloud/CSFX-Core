import type { Edge, Node } from '@xyflow/svelte';
import { CLUSTER_ID, INTERNET_ID, JUNCTION_ID, flowsOf, internetNode, trafficEdge, withTraffic } from '$lib/utils/topology-traffic';
import type { Topology, TopologyEdgeKind, TopologyNode, TopologyNodeKind } from '$lib/api/topology';

export interface TopologyVisibility {
    workloads: boolean;
    volumes: boolean;
    workloadTypes: string[];
    workloadStatuses: string[];
    nodeStatus: string;
    nodeRoles: string[];
    collapsedAgents: string[];
    collapsedRoles: string[];
    traffic: boolean;
}

export interface Point {
    x: number;
    y: number;
}

const UNASSIGNED_ID = 'unassigned';

const NODE_WIDTH: Record<TopologyNodeKind, number> = {
    cluster: 192,
    agent: 240,
    workload: 232,
    volume: 232,
    resource_group: 0,
};

const NODE_HEIGHT = { cluster: 40 };
const COLUMN_GAP = 96;
const COLUMNS_PER_ROW = 7;
const ROW_GAP = 72;
const TIER_LABEL_HEIGHT = 88;
const CLUSTER_GAP = 120;
const AGENT_HEIGHT = 192;
const CHILD_START_GAP = 40;
const CHILD_PITCH = 84;
const CHILD_OFFSET_X = 48;
const MOUNT_OFFSET_X = 240;

const INTERNET_GAP = 130;
const JUNCTION_SIZE = 14;
const BUS_DROP = 16;

const ANIMATED_EDGES = new Set<TopologyEdgeKind>(['runs', 'mounts']);

export const workloadType = (node: { data: Record<string, unknown> }) => (node.data.runtime_class === 'vm' ? 'vm' : 'container');

function agentVisible(node: TopologyNode, visibility: TopologyVisibility): boolean {
    const online = String(node.data.status ?? '').toLowerCase() === 'online';
    if (visibility.nodeStatus && (visibility.nodeStatus === 'online') !== online) return false;
    return visibility.nodeRoles.length === 0 || visibility.nodeRoles.includes(String(node.data.role));
}

function workloadVisible(node: TopologyNode, visibility: TopologyVisibility): boolean {
    if (!visibility.workloads) return false;
    if (visibility.workloadTypes.length > 0 && !visibility.workloadTypes.includes(workloadType(node))) return false;
    return visibility.workloadStatuses.length === 0 || visibility.workloadStatuses.includes(String(node.data.status));
}

function isVisible(node: TopologyNode, visibility: TopologyVisibility): boolean {
    if (node.kind === 'resource_group') return false;
    if (node.kind === 'agent') return agentVisible(node, visibility);
    if (node.kind === 'workload') return workloadVisible(node, visibility);
    if (node.kind === 'volume') return visibility.workloads && visibility.volumes;
    return true;
}

function visibleNodes(topology: Topology, visibility: TopologyVisibility): TopologyNode[] {
    const parents = new Map(topology.edges.filter((edge) => edge.kind === 'runs' || edge.kind === 'mounts').map((edge) => [edge.target, edge.source]));
    const direct = new Set(topology.nodes.filter((node) => isVisible(node, visibility)).map((node) => node.id));
    const hidden = new Set(
        topology.nodes
            .filter((node) => node.kind === 'agent' && (visibility.collapsedAgents.includes(node.id) || visibility.collapsedRoles.includes(String(node.data.role))))
            .map((node) => node.id),
    );
    const reachable = (id: string): boolean => {
        const parent = parents.get(id);
        return direct.has(id) && (parent === undefined || (!hidden.has(parent) && reachable(parent)));
    };
    return topology.nodes.filter((node) => reachable(node.id));
}

function toFlowNode(node: TopologyNode, groupColors: Map<string, string>, extra: Record<string, unknown> = {}): Node {
    const groupId = node.data.resource_group_id as string | null | undefined;
    return {
        id: node.id,
        type: node.kind,
        position: { x: 0, y: 0 },
        data: { label: node.label, ...node.data, groupColor: groupId ? groupColors.get(groupId) : undefined, ...extra },
    };
}

type TopologyEdgeData = Topology['edges'][number];

interface Row {
    edge: TopologyEdgeData;
    mounts: TopologyEdgeData[];
}

interface Column {
    parentId: string;
    role: string;
    rows: Row[];
}

interface Band {
    role: string;
    columns: Column[];
    labelled: boolean;
}

const TIERS = [
    { role: 'master', label: 'Control plane', description: 'Master nodes' },
    { role: 'worker', label: 'Compute', description: 'Worker nodes that run the workloads' },
    { role: 'storage', label: 'Storage', description: 'Storage nodes with bulk capacity' },
    { role: 'llm', label: 'AI and LLM', description: 'GPU nodes for inference and training' },
    { role: UNASSIGNED_ID, label: 'Waiting for a node', description: 'Workloads without a node' },
];


function flowEdge(id: string, source: string, target: string, kind: TopologyEdgeKind, extra: Partial<Edge> = {}): Edge {
    return {
        id,
        source,
        target,
        type: 'smoothstep',
        animated: ANIMATED_EDGES.has(kind),
        style: kind === 'unscheduled' || kind === 'unattached' ? 'stroke-dasharray: 6 4' : undefined,
        ...extra,
    };
}

function childrenByParent(edges: TopologyEdgeData[]): Map<string, TopologyEdgeData[]> {
    const grouped = new Map<string, TopologyEdgeData[]>();
    for (const edge of edges) {
        grouped.set(edge.source, [...(grouped.get(edge.source) ?? []), edge]);
    }
    return grouped;
}

function sortedByLabel(edges: TopologyEdgeData[], labels: Map<string, string>): TopologyEdgeData[] {
    return [...edges].sort((a, b) => (labels.get(a.target) ?? '').localeCompare(labels.get(b.target) ?? ''));
}

function rowsOf(
    direct: TopologyEdgeData[],
    children: Map<string, TopologyEdgeData[]>,
    labels: Map<string, string>,
): Row[] {
    return sortedByLabel(direct, labels).map((edge) => ({
        edge,
        mounts: sortedByLabel(children.get(edge.target) ?? [], labels),
    }));
}

function columnsOf(topology: Topology, edges: TopologyEdgeData[], visibleIds: Set<string>): Column[] {
    const labels = new Map(topology.nodes.map((node) => [node.id, node.label]));
    const children = childrenByParent(edges);
    const agents = topology.nodes
        .filter((node) => node.kind === 'agent' && visibleIds.has(node.id))
        .sort((a, b) => a.label.localeCompare(b.label));
    const agentIds = new Set(agents.map((agent) => agent.id));
    const columns = agents.map((agent) => ({
        parentId: agent.id,
        role: String(agent.data.role),
        rows: rowsOf(children.get(agent.id) ?? [], children, labels),
    }));
    const loose = (children.get(CLUSTER_ID) ?? []).filter((edge) => !agentIds.has(edge.target));
    return loose.length > 0
        ? [...columns, { parentId: UNASSIGNED_ID, role: UNASSIGNED_ID, rows: rowsOf(loose, children, labels) }]
        : columns;
}

function columnWidth(column: Column): number {
    const mounts = Math.max(0, ...column.rows.map((row) => row.mounts.length));
    return NODE_WIDTH.agent / 2 + CHILD_OFFSET_X + NODE_WIDTH.workload + MOUNT_OFFSET_X * mounts;
}

const LANES = [['master'], ['storage', 'worker', 'llm', UNASSIGNED_ID]];
const COLUMNS_PER_BAND: Record<string, number> = { storage: 3, llm: 2 };
const GROUP_GAP = 160;
const LABEL_INDENT = 16;
const LABEL_OFFSET_Y = 8;

function bandsOf(columns: Column[], role: string): Band[] {
    const members = columns.filter((column) => column.role === role);
    const size = COLUMNS_PER_BAND[role] ?? COLUMNS_PER_ROW;
    return Array.from({ length: Math.ceil(members.length / size) }, (_, index) => ({
        role,
        columns: members.slice(index * size, (index + 1) * size),
        labelled: index === 0,
    }));
}

function bandWidth(band: Band): number {
    return band.columns.reduce((sum, column) => sum + columnWidth(column), 0) + COLUMN_GAP * Math.max(0, band.columns.length - 1);
}

function bandHeight(band: Band): number {
    const rows = Math.max(0, ...band.columns.map((column) => column.rows.length));
    return TIER_LABEL_HEIGHT + AGENT_HEIGHT + (rows > 0 ? CHILD_START_GAP + rows * CHILD_PITCH : 0);
}

function placeColumn(column: Column, centerX: number, top: number, positions: Map<string, Point>) {
    const parentWidth = column.parentId === UNASSIGNED_ID ? NODE_WIDTH.cluster : NODE_WIDTH.agent;
    const agentY = top + TIER_LABEL_HEIGHT;
    positions.set(column.parentId, { x: centerX - parentWidth / 2, y: agentY });
    column.rows.forEach((row, rowIndex) => {
        const y = agentY + AGENT_HEIGHT + CHILD_START_GAP + rowIndex * CHILD_PITCH;
        const childX = centerX + CHILD_OFFSET_X;
        positions.set(row.edge.target, { x: childX, y });
        row.mounts.forEach((mount, mountIndex) => {
            positions.set(mount.target, { x: childX + MOUNT_OFFSET_X * (mountIndex + 1), y });
        });
    });
}

function tierLabel(band: Band, position: Point): Node {
    const tier = TIERS.find((entry) => entry.role === band.role) ?? TIERS[0];
    return {
        id: `tier:${band.role}`,
        type: 'tier',
        position,
        draggable: false,
        selectable: false,
        data: { role: band.role, label: tier.label, description: tier.description },
    };
}

function groupWidth(bands: Band[]): number {
    return Math.max(0, ...bands.map(bandWidth));
}

function groupHeight(bands: Band[]): number {
    return bands.reduce((sum, band) => sum + bandHeight(band), 0) + ROW_GAP * Math.max(0, bands.length - 1);
}

function laneWidth(groups: Band[][]): number {
    return groups.reduce((sum, bands) => sum + groupWidth(bands), 0) + GROUP_GAP * Math.max(0, groups.length - 1);
}

function placeGroup(bands: Band[], left: number, top: number, positions: Map<string, Point>, labels: Node[]) {
    const width = groupWidth(bands);
    let bandTop = top;
    for (const band of bands) {
        let x = left + (width - bandWidth(band)) / 2;
        if (band.labelled) labels.push(tierLabel(band, { x: x + NODE_WIDTH.agent / 2 + LABEL_INDENT, y: bandTop + LABEL_OFFSET_Y }));
        for (const column of band.columns) {
            placeColumn(column, x + NODE_WIDTH.agent / 2, bandTop, positions);
            x += columnWidth(column) + COLUMN_GAP;
        }
        bandTop += bandHeight(band) + ROW_GAP;
    }
}

function placeLanes(columns: Column[], positions: Map<string, Point>): { centerX: number; labels: Node[]; laneTops: number[] } {
    const lanes = LANES.map((roles) => roles.map((role) => bandsOf(columns, role)).filter((bands) => bands.length > 0)).filter(
        (groups) => groups.length > 0,
    );
    const widest = Math.max(0, ...lanes.map(laneWidth));
    const labels: Node[] = [];
    const laneTops: number[] = [];
    let top = NODE_HEIGHT.cluster + CLUSTER_GAP;
    for (const groups of lanes) {
        laneTops.push(top);
        let left = (widest - laneWidth(groups)) / 2;
        for (const bands of groups) {
            placeGroup(bands, left, top, positions, labels);
            left += groupWidth(bands) + GROUP_GAP;
        }
        top += Math.max(...groups.map(groupHeight)) + ROW_GAP;
    }
    return { centerX: widest / 2, labels, laneTops };
}

function columnEdges(column: Column): Edge[] {
    return column.rows.flatMap((row) => [
        flowEdge(row.edge.id, column.parentId, row.edge.target, row.edge.kind, { targetHandle: 'left' }),
        ...row.mounts.map((mount, index) =>
            flowEdge(
                mount.id,
                index === 0 ? row.edge.target : row.mounts[index - 1].target,
                mount.target,
                mount.kind,
                { type: 'straight', sourceHandle: 'right', targetHandle: 'left' },
            ),
        ),
    ]);
}

function unassignedNode(position: Point): Node {
    return {
        id: UNASSIGNED_ID,
        type: UNASSIGNED_ID,
        position,
        data: { label: 'Unassigned', icon: 'mdi:help-box-outline' },
    };
}

function controlPlaneEdges(visible: TopologyNode[], edges: TopologyEdgeData[]): Edge[] {
    const roles = new Map(visible.filter((node) => node.kind === 'agent').map((node) => [node.id, node.data.role]));
    const members = edges.filter((edge) => edge.kind === 'member');
    const masters = members.filter((edge) => roles.get(edge.target) === 'master');
    const followers = members.filter((edge) => roles.get(edge.target) !== 'master');
    if (masters.length === 0 || followers.length === 0) return members.map((edge) => flowEdge(edge.id, edge.source, edge.target, edge.kind));
    return [
        ...masters.map((edge) => flowEdge(edge.id, edge.source, edge.target, edge.kind)),
        ...masters.map((edge) => flowEdge(`${edge.target}:${JUNCTION_ID}`, edge.target, JUNCTION_ID, edge.kind)),
        ...followers.map((edge) => flowEdge(`${JUNCTION_ID}:${edge.target}`, JUNCTION_ID, edge.target, edge.kind)),
    ];
}

function withBusNearJunction(edges: Edge[], junctionBottom: number, positions: Map<string, Point>): Edge[] {
    return edges.map((edge) => {
        if (edge.source !== JUNCTION_ID) return edge;
        const span = (positions.get(edge.target)?.y ?? junctionBottom) - junctionBottom;
        const stepPosition = span > BUS_DROP ? BUS_DROP / span : 0.5;
        return { ...edge, type: 'traffic', data: { stepPosition } };
    });
}

function junctionNode(position: Point): Node {
    return { id: JUNCTION_ID, type: JUNCTION_ID, position, draggable: false, selectable: false, data: {} };
}

function agentState(node: TopologyNode, topology: Topology, visibility: TopologyVisibility): Record<string, unknown> {
    if (node.kind !== 'agent') return {};
    return {
        childCount: topology.edges.filter((edge) => edge.kind === 'runs' && edge.source === node.id).length,
        collapsed: visibility.collapsedAgents.includes(node.id) || visibility.collapsedRoles.includes(String(node.data.role)),
    };
}

export function resourceGroupColors(topology: Topology): Map<string, string> {
    return new Map(
        topology.nodes
            .filter((node) => node.kind === 'resource_group')
            .map((node) => [node.data.id as string, node.data.color as string]),
    );
}

export function layoutTopology(
    topology: Topology,
    visibility: TopologyVisibility,
): { nodes: Node[]; edges: Edge[] } {
    const groupColors = resourceGroupColors(topology);
    const visible = visibleNodes(topology, visibility);
    const visibleIds = new Set(visible.map((node) => node.id));
    const treeEdges = topology.edges.filter((edge) => visibleIds.has(edge.source) && visibleIds.has(edge.target));

    const columns = columnsOf(topology, treeEdges, visibleIds);
    const positions = new Map<string, Point>();
    const { centerX, labels, laneTops } = placeLanes(columns, positions);
    positions.set(CLUSTER_ID, { x: centerX - NODE_WIDTH.cluster / 2, y: 0 });

    const junctionY = laneTops.length > 1 ? laneTops[1] - ROW_GAP / 2 - JUNCTION_SIZE / 2 : 0;
    const memberEdges = withBusNearJunction(controlPlaneEdges(visible, treeEdges), junctionY + JUNCTION_SIZE, positions);
    const hasUnassigned = columns.some((column) => column.parentId === UNASSIGNED_ID);
    const unassignedEdges = hasUnassigned
        ? [flowEdge(`${CLUSTER_ID}:${UNASSIGNED_ID}`, CLUSTER_ID, UNASSIGNED_ID, 'unscheduled', { sourceHandle: 'right' })]
        : [];

    const flows = visibility.traffic ? flowsOf(visible, topology) : null;
    const nodes = visible.map((node) => ({
        ...toFlowNode(node, groupColors, { ...agentState(node, topology, visibility), flow: flows?.perNode.get(node.id) }),
        position: positions.get(node.id) ?? { x: 0, y: 0 },
    }));
    if (hasUnassigned) {
        nodes.push(unassignedNode(positions.get(UNASSIGNED_ID) ?? { x: 0, y: 0 }));
    }

    nodes.push(...labels);
    if (memberEdges.some((edge) => edge.source === JUNCTION_ID)) {
        nodes.push(junctionNode({ x: centerX - JUNCTION_SIZE / 2, y: junctionY }));
    }

    const treeFlowEdges = [...memberEdges, ...unassignedEdges, ...columns.flatMap(columnEdges)];
    if (!flows) return { nodes, edges: treeFlowEdges };
    nodes.push(internetNode({ x: centerX - NODE_WIDTH.cluster / 2, y: -INTERNET_GAP }, flows.total));
    const uplink = trafficEdge(flowEdge(`${INTERNET_ID}:${CLUSTER_ID}`, INTERNET_ID, CLUSTER_ID, 'member'), flows.total);
    return { nodes, edges: [uplink, ...withTraffic(treeFlowEdges, flows)] };
}
