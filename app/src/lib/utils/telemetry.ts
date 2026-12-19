import type { Span } from '$lib/api/telemetry';

export type LatencyTone = '' | 'warning' | 'danger';

export interface SpanRow {
    span: Span;
    depth: number;
}

const SLOW_MS = 300;
const CRITICAL_MS = 1000;
const MIN_CEILING_MS = 10;
const SECOND_MS = 1000;
const SERVICE_COLORS = ['var(--chart-cpu)', 'var(--chart-memory)', 'var(--chart-rx)', 'var(--chart-tx)', 'var(--warning)', 'var(--success)'];

export const LATENCY_SERIES = [
    { key: 'p50_ms', label: 'p50', color: 'var(--chart-cpu)', fillOpacity: 0.18 },
    { key: 'p95_ms', label: 'p95', color: 'var(--chart-memory)', fillOpacity: 0.22 },
    { key: 'p99_ms', label: 'p99', color: 'var(--chart-tx)', fillOpacity: 0.12 },
] as const;

export function formatDuration(ms: number): string {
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

export function serviceColor(service: string, services: string[]): string {
    const index = Math.max(0, services.indexOf(service));
    return SERVICE_COLORS[index % SERVICE_COLORS.length];
}

export function spanRows(spans: Span[]): SpanRow[] {
    const children = new Map<string | null, Span[]>();
    const known = new Set(spans.map((span) => span.span_id));
    for (const span of spans) {
        const parent = span.parent_span_id && known.has(span.parent_span_id) ? span.parent_span_id : null;
        children.set(parent, [...(children.get(parent) ?? []), span]);
    }
    const rows: SpanRow[] = [];
    const visit = (parent: string | null, depth: number) => {
        const ordered = [...(children.get(parent) ?? [])].sort((a, b) => a.offset_ms - b.offset_ms);
        for (const span of ordered) {
            rows.push({ span, depth });
            visit(span.span_id, depth + 1);
        }
    };
    visit(null, 0);
    return rows;
}
