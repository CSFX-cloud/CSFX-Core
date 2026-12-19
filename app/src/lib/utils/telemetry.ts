import type { EndpointLatency, Span } from '$lib/api/telemetry';

export type LatencyTone = '' | 'warning' | 'danger';

export interface SpanNode {
    span: Span;
    depth: number;
    guides: boolean[];
    last: boolean;
    childCount: number;
}

export interface AttributeRow {
    key: string;
    label: string;
    depth: number;
    value: string | null;
}

const SLOW_MS = 300;
const CRITICAL_MS = 1000;
const MIN_CEILING_MS = 10;
const SECOND_MS = 1000;

export const LATENCY_SERIES = [
    { key: 'p50_ms', label: 'p50', color: 'var(--chart-cpu)', fillOpacity: 0.18 },
    { key: 'p95_ms', label: 'p95', color: 'var(--chart-memory)', fillOpacity: 0.22 },
    { key: 'p99_ms', label: 'p99', color: 'var(--chart-tx)', fillOpacity: 0.12 },
] as const;

export function formatDuration(ms: number): string {
    if (ms === 0) return '0 ms';
    if (ms < 1) return '<1 ms';
    if (ms < SECOND_MS) return `${Math.round(ms)} ms`;
    return `${(ms / SECOND_MS).toFixed(2)} s`;
}

export function latencyTone(ms: number): LatencyTone {
    if (ms >= CRITICAL_MS) return 'danger';
    return ms >= SLOW_MS ? 'warning' : '';
}

export function errorRate(errors: number, requests: number): number {
    return requests > 0 ? errors / requests : 0;
}

export function latencyCeiling(values: number[]): number {
    const peak = Math.max(0, ...values);
    if (peak <= MIN_CEILING_MS) return MIN_CEILING_MS;
    const magnitude = 10 ** Math.floor(Math.log10(peak));
    return Math.ceil(peak / magnitude) * magnitude;
}

export type SpanCategory = 'http' | 'db' | 'cache' | 'queue' | 'internal';

export function spanCategory(span: Span): SpanCategory {
    const system = span.attributes['db.system'];
    if (system) return system === 'redis' ? 'cache' : 'db';
    if (span.attributes['messaging.destination']) return 'queue';
    return span.attributes['http.request.method'] ? 'http' : 'internal';
}

export function endpointKey(endpoint: EndpointLatency): string {
    return `${endpoint.service} ${endpoint.method} ${endpoint.route}`;
}

const REDACTION_MARKERS = ['[redacted]', '***'];

export function isRedacted(value: string): boolean {
    return REDACTION_MARKERS.some((marker) => value.includes(marker));
}

export const TIMELINE_TICKS = [0, 0.25, 0.5, 0.75];

function childrenByParent(spans: Span[]): Map<string | null, Span[]> {
    const known = new Set(spans.map((span) => span.span_id));
    const children = new Map<string | null, Span[]>();
    for (const span of spans) {
        const parent = span.parent_span_id && known.has(span.parent_span_id) ? span.parent_span_id : null;
        children.set(parent, [...(children.get(parent) ?? []), span]);
    }
    for (const siblings of children.values()) siblings.sort((a, b) => a.offset_ms - b.offset_ms);
    return children;
}

export function spanTree(spans: Span[], collapsed: ReadonlySet<string>): SpanNode[] {
    const children = childrenByParent(spans);
    const nodes: SpanNode[] = [];
    const visit = (parent: string | null, guides: boolean[]) => {
        const siblings = children.get(parent) ?? [];
        siblings.forEach((span, index) => {
            const last = index === siblings.length - 1;
            nodes.push({ span, depth: guides.length, guides, last, childCount: children.get(span.span_id)?.length ?? 0 });
            if (!collapsed.has(span.span_id)) visit(span.span_id, [...guides, !last]);
        });
    };
    visit(null, []);
    return nodes;
}

export function spanOperation(span: Span): string {
    const system = span.attributes['db.system'];
    if (system) return `db.${system}`;
    if (span.attributes['messaging.destination']) return span.kind === 'producer' ? 'queue.publish' : 'queue.process';
    if (span.attributes['http.request.method']) return `http.${span.kind}`;
    return span.kind;
}

export function attributeRows(attributes: Record<string, string>): AttributeRow[] {
    const rows: AttributeRow[] = [];
    const seen = new Set<string>();
    for (const key of Object.keys(attributes).sort()) {
        const parts = key.split('.');
        parts.forEach((label, depth) => {
            const path = parts.slice(0, depth + 1).join('.');
            if (seen.has(path)) return;
            seen.add(path);
            rows.push({ key: path, label, depth, value: depth === parts.length - 1 ? attributes[key] : null });
        });
    }
    return rows;
}
