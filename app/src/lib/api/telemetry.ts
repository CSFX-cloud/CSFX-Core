import { api, buildQuery } from './http';

export interface TelemetryFilter {
    resource_group_id?: string;
    from?: string;
    service?: string;
    q?: string;
}

export interface LatencyPoint {
    start: string;
    p50_ms: number;
    p95_ms: number;
    p99_ms: number;
    requests: number;
    errors: number;
}

export interface EndpointLatency {
    service: string;
    method: string;
    route: string;
    requests: number;
    errors: number;
    p50_ms: number;
    p95_ms: number;
    p99_ms: number;
}

export interface LatencyOverview {
    services: string[];
    series: LatencyPoint[];
    endpoints: EndpointLatency[];
}

export interface TraceFilter extends TelemetryFilter {
    errors_only?: boolean;
    min_duration_ms?: number;
    limit?: number;
    offset?: number;
}

export interface TraceSummary {
    trace_id: string;
    root_service: string;
    root_name: string;
    status_code: number | null;
    duration_ms: number;
    span_count: number;
    error: boolean;
    started_at: string;
}

export interface TraceList {
    services: string[];
    traces: TraceSummary[];
    total: number;
    error_count: number;
    p95_ms: number;
}

export interface Span {
    span_id: string;
    parent_span_id: string | null;
    service: string;
    name: string;
    kind: 'server' | 'client' | 'internal' | 'producer' | 'consumer';
    offset_ms: number;
    duration_ms: number;
    error: boolean;
    attributes: Record<string, string>;
}

export interface TraceDetail extends TraceSummary {
    spans: Span[];
}

export const getLatencyOverview = (filter: TelemetryFilter) =>
    api<LatencyOverview>('GET', `/telemetry/latency${buildQuery(filter)}`);

export const listTraces = (filter: TraceFilter) =>
    api<TraceList>('GET', `/telemetry/traces${buildQuery(filter)}`);

export const getTrace = (traceId: string) =>
    api<TraceDetail>('GET', `/telemetry/traces/${encodeURIComponent(traceId)}`);
