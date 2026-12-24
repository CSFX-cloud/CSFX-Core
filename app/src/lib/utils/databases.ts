import type { AdviceKind, DatabaseBackup, DatabaseStatus, LoadCounters } from '$lib/api/databases';

export const ADVICE: Record<AdviceKind, { title: string; reason: string }> = {
    invalid_index: { title: 'Broken index', reason: 'It is kept up to date but never used. Rebuild it.' },
    unindexed_foreign_key: { title: 'Foreign key without index', reason: 'Deletes and updates on the referenced table scan this whole table.' },
    sequential_scans: { title: 'Table is mostly read in full', reason: 'Check the queries on it, a matching index is probably missing.' },
    dead_rows: { title: 'Many dead rows', reason: 'Deleted and updated rows still take space and slow down reads.' },
    missing_primary_key: { title: 'No primary key', reason: 'Rows cannot be addressed safely and logical replication cannot update them.' },
    unused_index: { title: 'Unused index', reason: 'It slows down writes. Replicas may still use it, so check them before you drop it.' },
};

export function lastBackup(status: DatabaseStatus | null): DatabaseBackup | null {
    const usable = status?.backups?.items.filter((backup) => !backup.failed) ?? [];
    return usable.reduce<DatabaseBackup | null>((newest, backup) => (!newest || backup.finished_at > newest.finished_at ? backup : newest), null);
}

export function restoreWindowStart(status: DatabaseStatus | null): string | null {
    const ends = status?.backups?.items.filter((backup) => !backup.failed).map((backup) => backup.finished_at) ?? [];
    return ends.sort()[0] ?? null;
}

export function toLocalInput(date: Date): string {
    const shifted = new Date(date.getTime() - date.getTimezoneOffset() * 60_000);
    return shifted.toISOString().slice(0, 19);
}

export interface LoadSample {
    at: number;
    leader: string | null;
    counters: LoadCounters;
}

export interface LoadPoint {
    bucket: string;
    reads: number;
    writes: number;
    queries: number;
    latency: number;
}

const MIN_SAMPLE_SECONDS = 1;

export function loadPoint(previous: LoadSample, current: LoadSample): LoadPoint | null {
    const seconds = (current.at - previous.at) / 1000;
    if (previous.leader !== current.leader || seconds < MIN_SAMPLE_SECONDS) return null;
    const difference = (key: keyof LoadCounters) => (current.counters[key] ?? 0) - (previous.counters[key] ?? 0);
    const [reads, writes, queries, queryMs] = [difference('rows_read'), difference('rows_written'), difference('queries'), difference('query_ms')];
    if (Math.min(reads, writes, queries, queryMs) < 0) return null;
    return { bucket: new Date(current.at).toISOString(), reads: reads / seconds, writes: writes / seconds, queries: queries / seconds, latency: queries > 0 ? queryMs / queries : 0 };
}

export const formatCount = (value: number) => new Intl.NumberFormat('en-US', { notation: 'compact', maximumFractionDigits: 1 }).format(value);

export const formatMilliseconds = (value: number) => (value >= 1000 ? `${+(value / 1000).toFixed(1)} s` : `${+value.toFixed(1)} ms`);
