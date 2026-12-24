import { api, buildQuery } from './http';

export type FunctionRuntime = 'nodejs' | 'python' | 'image';
export type JobStatus = 'queued' | 'dead';
export type InvocationSource = 'http' | 'test' | 'async' | 'schedule';

export interface FunctionSettings {
    handler: string | null;
    memory_mib: number;
    timeout_seconds: number;
    min_instances: number;
    max_instances: number;
    env_vars: Record<string, string>;
}

export interface CreateFunctionRequest extends FunctionSettings {
    name: string;
    runtime: FunctionRuntime;
}

export interface ServerlessFunction extends Omit<CreateFunctionRequest, 'env_vars'> {
    id: string;
    resource_group_id: string;
    env_vars: Record<string, string> | null;
    current_version_id: string | null;
    created_at: string;
    updated_at: string;
}

export interface FunctionVersion {
    id: string;
    number: number;
    image: string;
    size_bytes: number;
    created_at: string;
    active: boolean;
}

export interface SourceFile {
    path: string;
    content: string;
}

export interface FunctionSource {
    files: SourceFile[];
    other_files: number;
}

export interface SourceChanges {
    base_version_id: string | null;
    files: SourceFile[];
    removed: string[];
}

export interface FunctionRequest {
    method: string;
    path: string;
    headers: Record<string, string>;
    body: string;
}

export interface InvokeResult {
    request_id: string;
    status: number;
    headers: Record<string, string>;
    body: string;
    is_base64: boolean;
    logs: string;
    cold_start: boolean;
    duration_ms: number;
}

export interface FunctionInvocation {
    id: string;
    version_id: string | null;
    job_id: string | null;
    source: InvocationSource;
    method: string;
    path: string;
    status_code: number;
    error: string | null;
    cold_start: boolean;
    duration_ms: number;
    memory_mib: number;
    log: string;
    started_at: string;
}

export interface InvocationFilter {
    before?: string;
    failed?: boolean;
    limit?: number;
}

export interface FunctionMetricsPoint {
    start: string;
    invocations: number;
    errors: number;
    average_ms: number;
}

export interface FunctionMetrics {
    hours: number;
    totals: {
        invocations: number;
        errors: number;
        throttled: number;
        cold_starts: number;
        average_ms: number;
        p95_ms: number;
        gb_seconds: number;
    };
    series: FunctionMetricsPoint[];
}

export interface FunctionJob {
    id: string;
    source: InvocationSource;
    status: JobStatus;
    attempts: number;
    due_at: string;
    last_error: string | null;
    created_at: string;
}

export interface ScheduleRequest extends FunctionRequest {
    expression: string;
    enabled: boolean;
}

export interface FunctionSchedule extends ScheduleRequest {
    id: string;
    next_run_at: string | null;
    last_run_at: string | null;
}

export interface FunctionQuotaLimits {
    max_functions: number;
    max_memory_mib: number;
}

export interface FunctionQuota extends FunctionQuotaLimits {
    used: { functions: number; memory_mib: number };
}

const functionsPath = (groupId: string) => `/resource-groups/${groupId}/functions`;
const functionPath = (groupId: string, functionId: string) => `${functionsPath(groupId)}/${functionId}`;

export const listFunctions = (groupId: string) =>
    api<ServerlessFunction[]>('GET', functionsPath(groupId));

export const createFunction = (groupId: string, request: CreateFunctionRequest) =>
    api<ServerlessFunction>('POST', functionsPath(groupId), request);

export const getFunction = (groupId: string, functionId: string) =>
    api<ServerlessFunction>('GET', functionPath(groupId, functionId));

export const updateFunction = (groupId: string, functionId: string, settings: FunctionSettings) =>
    api<ServerlessFunction>('PUT', functionPath(groupId, functionId), settings);

export const deleteFunction = (groupId: string, functionId: string) =>
    api<void>('DELETE', functionPath(groupId, functionId));

export const listFunctionVersions = (groupId: string, functionId: string) =>
    api<FunctionVersion[]>('GET', `${functionPath(groupId, functionId)}/versions`);

export const deployFunction = (groupId: string, functionId: string, artifact: { code_base64: string } | { image: string } | { source: SourceChanges }) =>
    api<ServerlessFunction>('POST', `${functionPath(groupId, functionId)}/versions`, artifact);

export const getFunctionSource = (groupId: string, functionId: string, versionId: string) =>
    api<FunctionSource>('GET', `${functionPath(groupId, functionId)}/versions/${versionId}/source`);

export const promoteFunctionVersion = (groupId: string, functionId: string, versionId: string) =>
    api<ServerlessFunction>('POST', `${functionPath(groupId, functionId)}/versions/${versionId}/promote`);

export const invokeFunction = (groupId: string, functionId: string, request: FunctionRequest) =>
    api<InvokeResult>('POST', `${functionPath(groupId, functionId)}/invoke`, request);

export const listInvocations = (groupId: string, functionId: string, filter: InvocationFilter) =>
    api<FunctionInvocation[]>('GET', `${functionPath(groupId, functionId)}/invocations${buildQuery(filter)}`);

export const getFunctionMetrics = (groupId: string, functionId: string, hours: number) =>
    api<FunctionMetrics>('GET', `${functionPath(groupId, functionId)}/metrics${buildQuery({ hours })}`);

export const listFunctionJobs = (groupId: string, functionId: string) =>
    api<FunctionJob[]>('GET', `${functionPath(groupId, functionId)}/jobs`);

export const queueFunction = (groupId: string, functionId: string, request: FunctionRequest) =>
    api<{ job_id: string }>('POST', `${functionPath(groupId, functionId)}/jobs`, request);

export const retryFunctionJob = (groupId: string, functionId: string, jobId: string) =>
    api<void>('POST', `${functionPath(groupId, functionId)}/jobs/${jobId}/retry`);

export const deleteFunctionJob = (groupId: string, functionId: string, jobId: string) =>
    api<void>('DELETE', `${functionPath(groupId, functionId)}/jobs/${jobId}`);

export const listSchedules = (groupId: string, functionId: string) =>
    api<FunctionSchedule[]>('GET', `${functionPath(groupId, functionId)}/schedules`);

export const createSchedule = (groupId: string, functionId: string, schedule: ScheduleRequest) =>
    api<FunctionSchedule>('POST', `${functionPath(groupId, functionId)}/schedules`, schedule);

export const updateSchedule = (groupId: string, functionId: string, scheduleId: string, schedule: ScheduleRequest) =>
    api<FunctionSchedule>('PUT', `${functionPath(groupId, functionId)}/schedules/${scheduleId}`, schedule);

export const deleteSchedule = (groupId: string, functionId: string, scheduleId: string) =>
    api<void>('DELETE', `${functionPath(groupId, functionId)}/schedules/${scheduleId}`);

export const getFunctionQuota = (groupId: string) =>
    api<FunctionQuota>('GET', `/resource-groups/${groupId}/function-quota`);

export const updateFunctionQuota = (groupId: string, limits: FunctionQuotaLimits) =>
    api<FunctionQuota>('PUT', `/resource-groups/${groupId}/function-quota`, limits);
