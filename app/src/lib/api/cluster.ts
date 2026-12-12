import { api } from './http';

export interface ClusterVip {
    address: string;
    prefix_length: number;
    router_id: number;
}

export const getClusterVip = async (): Promise<ClusterVip | null> =>
    (await api<{ vip: ClusterVip | null }>('GET', '/cluster/vip')).vip;

export const updateClusterVip = async (vip: ClusterVip): Promise<ClusterVip> =>
    (await api<{ vip: ClusterVip }>('PUT', '/cluster/vip', vip)).vip;

const MASTER_SCHEDULING_PATH = '/admin/settings/master-scheduling';

export const getMasterScheduling = async (): Promise<boolean> =>
    (await api<{ enabled: boolean }>('GET', MASTER_SCHEDULING_PATH)).enabled;

export const updateMasterScheduling = async (enabled: boolean): Promise<boolean> =>
    (await api<{ enabled: boolean }>('PUT', MASTER_SCHEDULING_PATH, { enabled })).enabled;
