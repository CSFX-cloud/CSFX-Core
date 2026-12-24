import { api, buildQuery } from './http';

export type DatabaseTier = 'single' | 'ha';

export interface DatabaseSize {
    cpu_millicores: number;
    memory_bytes: number;
    disk_gb: number;
}

export interface DatabaseNode {
    id: string;
    name: string;
    status: string;
    agent_id: string | null;
}

export interface ManagedDatabase extends DatabaseSize {
    id: string;
    name: string;
    version: string;
    tier: DatabaseTier;
    replicas: number;
    synchronous: boolean;
    pooler: boolean;
    backup_retention_days: number;
    database: string;
    owner: string;
    restore: { source_id: string; target_time: string } | null;
    retirement: { requested_at: string; keep_until: string } | null;
    status: string;
    status_reason: string | null;
    host: string | null;
    address: string | null;
    primary_port: number;
    replica_port: number;
    nodes: DatabaseNode[];
    created_at: string;
}

export interface CreateDatabaseRequest extends DatabaseSize {
    name: string;
    version?: string;
    tier: DatabaseTier;
    replicas: number;
    synchronous: boolean;
    pooler: boolean;
    backup_retention_days: number;
    database?: string;
    restore?: { source_id: string; target_time: string };
}

export type UpdateDatabaseRequest = Partial<DatabaseSize & Pick<ManagedDatabase, 'replicas' | 'synchronous'>>;

export interface DatabaseMember {
    name: string;
    role: string;
    state: string;
    timeline: number | null;
    lag_bytes: number | null;
}

export interface DatabaseBackup {
    label: string;
    type: string;
    started_at: string;
    finished_at: string;
    database_bytes: number;
    stored_bytes: number;
    failed: boolean;
}

export interface LoadCounters {
    rows_read: number;
    rows_written: number;
    queries: number | null;
    query_ms: number | null;
}

export interface LeaderState {
    database_bytes: number;
    last_archived_at: string | null;
    last_archive_failure_at: string | null;
    archive_failing: boolean;
    load: LoadCounters;
}

export interface DatabaseStatus {
    leader: string | null;
    synchronous: boolean;
    members: DatabaseMember[];
    database: LeaderState | null;
    backups: { enabled: boolean; running: boolean; error: string | null; items: DatabaseBackup[] } | null;
}

export interface TableColumn {
    name: string;
    type: string;
    nullable: boolean;
    default_value: string | null;
    primary_key: boolean;
}

export interface TableIndex {
    name: string;
    definition: string;
    bytes: number;
    is_unique: boolean;
}

export interface DatabaseTable {
    id: number;
    schema: string;
    name: string;
    is_view: boolean;
    estimated_rows: number;
    total_bytes: number;
    columns: TableColumn[];
    indexes: TableIndex[];
}

export interface TableRelation {
    id: number;
    name: string;
    source: number;
    target: number;
    source_columns: string[];
    target_columns: string[];
}

export interface DatabaseSchema {
    tables: DatabaseTable[];
    relations: TableRelation[];
    truncated: boolean;
}

export interface TableRows {
    columns: string[];
    rows: (string | null)[][];
    has_more: boolean;
}

export interface SqlResult {
    columns: { name: string; type: string }[];
    rows: (string | null)[][];
    truncated: boolean;
    message: string | null;
    duration_ms: number;
}

export type AdviceKind = 'invalid_index' | 'unindexed_foreign_key' | 'sequential_scans' | 'dead_rows' | 'missing_primary_key' | 'unused_index';

export interface DatabaseInsights {
    activity: {
        connections: number;
        max_connections: number;
        cache_hit_ratio: number | null;
        commits: number;
        rollbacks: number;
        deadlocks: number;
        temp_bytes: number;
        waiting: number;
        longest_transaction_seconds: number;
    };
    queries: { id: string; query: string; calls: number; rows: number; total_ms: number; mean_ms: number; share: number | null; cache_hit_ratio: number | null }[];
    advice: { kind: AdviceKind; object: string; detail: string | null; statement: string | null }[];
}

export interface DatabaseCredentials {
    username: string;
    database: string;
    password: string;
    url: string;
    read_only_url: string;
    ca_certificate: string;
}

const base = (groupId: string) => `/resource-groups/${groupId}/databases`;
const item = (groupId: string, databaseId: string) => `${base(groupId)}/${databaseId}`;

export const listDatabases = (groupId: string) => api<ManagedDatabase[]>('GET', base(groupId));

export const listDatabaseVersions = (groupId: string) => api<string[]>('GET', `${base(groupId)}/versions`);

export const createDatabase = (groupId: string, request: CreateDatabaseRequest) => api<ManagedDatabase>('POST', base(groupId), request);

export const getDatabase = (groupId: string, databaseId: string) => api<ManagedDatabase>('GET', item(groupId, databaseId));

export const updateDatabase = (groupId: string, databaseId: string, request: UpdateDatabaseRequest) =>
    api<ManagedDatabase>('PATCH', item(groupId, databaseId), request);

export const deleteDatabase = (groupId: string, databaseId: string, keepBackupsDays?: number) =>
    api<void>('DELETE', `${item(groupId, databaseId)}${keepBackupsDays ? `?keep_backups_days=${keepBackupsDays}` : ''}`);

export const getDatabaseStatus = (groupId: string, databaseId: string) => api<DatabaseStatus>('GET', `${item(groupId, databaseId)}/status`);

export const getDatabaseSchema = (groupId: string, databaseId: string) => api<DatabaseSchema>('GET', `${item(groupId, databaseId)}/schema`);

export const getTableRows = (groupId: string, databaseId: string, table: DatabaseTable, offset: number) =>
    api<TableRows>('GET', `${item(groupId, databaseId)}/rows${buildQuery({ schema: table.schema, table: table.name, offset })}`);

export const runDatabaseSql = (groupId: string, databaseId: string, sql: string) =>
    api<SqlResult>('POST', `${item(groupId, databaseId)}/query`, { sql });

export const getDatabaseInsights = (groupId: string, databaseId: string) => api<DatabaseInsights>('GET', `${item(groupId, databaseId)}/insights`);

export const switchOverDatabase = (groupId: string, databaseId: string, candidate: string) =>
    api<{ message: string }>('POST', `${item(groupId, databaseId)}/switchover`, { candidate });

export const startDatabaseBackup = (groupId: string, databaseId: string) => api<void>('POST', `${item(groupId, databaseId)}/backups`);

export const getDatabaseCredentials = (groupId: string, databaseId: string) => api<DatabaseCredentials>('GET', `${item(groupId, databaseId)}/credentials`);

export const rotateDatabasePassword = (groupId: string, databaseId: string) =>
    api<DatabaseCredentials>('POST', `${item(groupId, databaseId)}/credentials/rotate`);
