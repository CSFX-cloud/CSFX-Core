import type { BackupKind, ExportStatus, ScopeKind } from '$lib/api/exports';
import type { Tone } from '$lib/utils/dashboard';

export const SCOPES: { kind: ScopeKind; label: string; description: string; needsResource: boolean }[] = [
    { kind: 'config', label: 'Configuration', description: 'Settings, users, roles, resource groups and networks. No tenant data.', needsResource: false },
    { kind: 'full', label: 'Everything', description: 'Configuration, database, etcd and all tenant data.', needsResource: false },
    { kind: 'resource_group', label: 'Resource group', description: 'Workloads, volumes and buckets of one resource group.', needsResource: true },
    { kind: 'workload', label: 'Workload', description: 'One workload and the boot disk of a vm.', needsResource: true },
    { kind: 'volume', label: 'Volume', description: 'One volume image.', needsResource: true },
    { kind: 'bucket', label: 'Bucket', description: 'All objects of one bucket.', needsResource: true },
];

export const BACKUP_KINDS: { kind: BackupKind; label: string; description: string }[] = [
    { kind: 'full', label: 'Full', description: 'Stores every artifact again. Restores without any other export.' },
    { kind: 'incremental', label: 'Incremental', description: 'Stores only artifacts that changed since the last export of the same scope and target. Without an earlier export it becomes a full backup. Keep the earlier exports, a restore reads unchanged artifacts from them.' },
];

export function backupKindLabel(kind: BackupKind): string {
    return BACKUP_KINDS.find((item) => item.kind === kind)?.label ?? kind;
}

export const RESTORABLE_SCOPES: ScopeKind[] = ['config', 'resource_group', 'workload', 'volume', 'bucket'];

export function scopeLabel(kind: ScopeKind): string {
    return SCOPES.find((scope) => scope.kind === kind)?.label ?? kind;
}

export function exportTone(status: ExportStatus): Tone {
    if (status === 'completed') return 'success';
    return status === 'failed' ? 'danger' : 'warning';
}
