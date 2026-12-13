import type { Edge, Node } from '@xyflow/svelte';
import type { Topology, TopologyNode } from '$lib/api/topology';

export interface Flow {
    rx: number;
    tx: number;
}

export const INTERNET_ID = 'internet';
export const CLUSTER_ID = 'cluster';
export const JUNCTION_ID = 'junction';

const KILO = 1000;
const NO_FLOW: Flow = { rx: 0, tx: 0 };

const flowOf = (node: TopologyNode): Flow => ({
    rx: Number(node.data.ingress_mbps ?? 0),
    tx: Number(node.data.egress_mbps ?? 0),
});

const addFlow = (a: Flow, b: Flow): Flow => ({ rx: a.rx + b.rx, tx: a.tx + b.tx });

const shareOf = (flow: Flow, parts: number): Flow => ({ rx: flow.rx / parts, tx: flow.tx / parts });

export function formatRate(mbps: number): string {
    if (mbps >= KILO) return `${(mbps / KILO).toFixed(2)} Gbps`;
    if (mbps >= 1) return `${mbps.toFixed(mbps >= 100 ? 0 : 1)} Mbps`;
    return `${Math.round(mbps * KILO)} Kbps`;
}

export function trafficEdge(edge: Edge, flow: Flow): Edge {
    if (flow.rx + flow.tx <= 0) return edge;
    return { ...edge, type: 'traffic', animated: false, style: undefined, data: { ...edge.data, ...flow } };
}

interface Flows {
    perNode: Map<string, Flow>;
    total: Flow;
    masters: string[];
}

export function flowsOf(visible: TopologyNode[], topology: Topology): Flows {
    const hosts = new Map(topology.edges.filter((edge) => edge.kind === 'runs').map((edge) => [edge.target, edge.source]));
    const workloads = visible.filter((node) => node.kind === 'workload');
    const perNode = new Map(workloads.map((node) => [node.id, flowOf(node)]));
    for (const node of workloads) {
        const host = hosts.get(node.id) ?? '';
        perNode.set(host, addFlow(perNode.get(host) ?? NO_FLOW, flowOf(node)));
    }
    const total = workloads.map(flowOf).reduce(addFlow, NO_FLOW);
    perNode.set(CLUSTER_ID, total);
    const masters = visible.filter((node) => node.kind === 'agent' && node.data.role === 'master').map((node) => node.id);
    return { perNode, total, masters };
}

export function withTraffic(edges: Edge[], flows: Flows): Edge[] {
    const masterShare = shareOf(flows.total, Math.max(1, flows.masters.length));
    return edges.map((edge) => {
        const flow = flows.perNode.get(edge.target) ?? NO_FLOW;
        const carriesMaster = flows.masters.includes(edge.target) || flows.masters.includes(edge.source);
        return trafficEdge(edge, carriesMaster ? masterShare : flow);
    });
}

export function internetNode(position: { x: number; y: number }, total: Flow): Node {
    return { id: INTERNET_ID, type: INTERNET_ID, position, draggable: false, data: { label: 'Internet', flow: total } };
}
