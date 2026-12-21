import { api } from './http';

export type CephPhase = 'inactive' | 'bootstrapping' | 'active';

export interface CephNode {
    agent_id: string;
    data_free_bytes: number;
    free_disks: { path: string; size_bytes: number }[];
    has_cluster_secrets: boolean;
    mon: boolean;
    osd_id: number | null;
    osd_device: string | null;
    osd_file_bytes: number | null;
    osd_out: boolean;
}

export interface CephClusterHealth {
    quorum_names: string[];
    health: { status: string };
    osdmap: { num_osds: number; num_up_osds: number; num_in_osds: number };
    pgmap: { bytes_used: number; bytes_total: number };
}

export interface CephStatus {
    phase: CephPhase;
    fsid: string | null;
    status: CephClusterHealth | null;
    osd_file_max_bytes: number | null;
    nodes: CephNode[];
}

export interface CephSettings {
    osd_file_max_gb: number | null;
}

const SETTINGS_PATH = '/admin/settings/ceph';

export const getCephStatus = () => api<CephStatus>('GET', '/storage/ceph');

export const getCephSettings = () => api<CephSettings>('GET', SETTINGS_PATH);

export const updateCephSettings = (settings: CephSettings) => api<CephSettings>('PUT', SETTINGS_PATH, settings);
