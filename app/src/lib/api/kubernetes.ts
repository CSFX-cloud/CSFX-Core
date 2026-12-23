import { api, openSocketUrl } from './http';

export type ClusterMode = 'managed' | 'unmanaged';

export interface NodeSize {
    cpu_millicores: number;
    memory_bytes: number;
    disk_gb: number;
}

export interface NodePool extends NodeSize {
    name: string;
    count: number;
    labels?: Record<string, string>;
    taints?: string[];
}

export interface ClusterNode {
    id: string;
    name: string;
    status: string;
    agent_id: string | null;
}

export interface Cluster {
    id: string;
    name: string;
    mode: ClusterMode;
    version: string;
    control_plane: number;
    control_plane_size: NodeSize;
    pools: NodePool[];
    status: string;
    status_reason: string | null;
    endpoint: string | null;
    nodes: ClusterNode[];
    created_at: string;
}

export interface CreateClusterRequest {
    name: string;
    mode: ClusterMode;
    version: string;
    control_plane: number;
    control_plane_size: NodeSize;
    pools: NodePool[];
}

const base = (groupId: string) => `/resource-groups/${groupId}/kubernetes`;

export const listClusters = (groupId: string) => api<Cluster[]>('GET', base(groupId));

export const listClusterVersions = (groupId: string) =>
    api<{ versions: string[] }>('GET', `${base(groupId)}/versions`);

export const createCluster = (groupId: string, request: CreateClusterRequest) =>
    api<Cluster>('POST', base(groupId), request);

export const updateClusterPools = (groupId: string, clusterId: string, pools: NodePool[]) =>
    api<Cluster>('PUT', `${base(groupId)}/${clusterId}/pools`, { pools });

export const createKubeconfig = (groupId: string, clusterId: string) =>
    api<{ kubeconfig: string; expires_at: number }>('POST', `${base(groupId)}/${clusterId}/kubeconfig`);

export const deleteCluster = (groupId: string, clusterId: string) =>
    api<void>('DELETE', `${base(groupId)}/${clusterId}`);

export interface KubeNode {
    name: string;
    ready: boolean;
    version: string;
}

export interface KubePod {
    namespace: string;
    name: string;
    phase: string;
    node: string;
    ready: number;
    containers: number;
}

export interface KubeService {
    namespace: string;
    name: string;
    kind: string;
    cluster_ip: string;
    ports: string;
}

export interface ClusterContents {
    nodes: KubeNode[];
    pods: KubePod[];
    services: KubeService[];
}

export const getCluster = (groupId: string, clusterId: string) => api<Cluster>('GET', `${base(groupId)}/${clusterId}`);

export const getClusterContents = (groupId: string, clusterId: string) =>
    api<ClusterContents>('GET', `${base(groupId)}/${clusterId}/contents`);

const SHELL_SETUP =
    'export PATH="$PATH:/var/lib/rancher/rke2/bin" KUBECONFIG=/etc/rancher/rke2/rke2.yaml CRI_CONFIG_FILE=/var/lib/rancher/rke2/agent/etc/crictl.yaml\n';

export async function openNodeShell(groupId: string, clusterId: string, nodeId: string): Promise<WebSocket> {
    const url = await openSocketUrl(`${base(groupId)}/${clusterId}/nodes/${nodeId}/shell/ticket`, `/workloads/${nodeId}/exec`);
    const socket = new WebSocket(url);
    socket.addEventListener('open', () => socket.send(SHELL_SETUP));
    return socket;
}
