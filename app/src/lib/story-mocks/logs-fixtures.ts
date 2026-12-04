import type { FacetCount, LogEntry, LogsFacets, LogsResponse, LogsTrendPoint } from "$lib/api/logs";
import { sampleNodes } from "./cluster-fixtures";
import sampleCef from "./csfx-logs.cef?raw";
import { sampleUsers } from "./resource-group-fixtures";

const CEF_HEADER_FIELDS = 7;
const MIN_VALID_TIMESTAMP_MS = 1e12;
const TREND_BUCKETS = 48;
const DEFAULT_LIMIT = 100;
const DAY_MS = 86_400_000;
const GAP_SEED = 7919;
const GAP_MODULUS = 13;
const GAP_WAVE_BASE = 1.4;
const GAP_WAVE_PERIOD = 18;
const MINUTE_MS = 60_000;
const UNESCAPED_PIPE = /(?<!\\)\|/;
const EXTENSION_PAIR = /(\w+)=((?:\\=|[^=])*?)(?=\s\w+=|$)/g;
const SEVERITY_LEVELS: Record<string, string> = { "3": "INFO", "5": "WARN", "8": "ERROR" };

const AUDIT_EVENTS: { action: string; targetType: string; targetId: string; actor: number; minutesAgo: number }[] = [
    { action: "auth.login", targetType: "session", targetId: "-", actor: 0, minutesAgo: 6 },
    { action: "workloads.create", targetType: "workloads", targetId: "web-01", actor: 0, minutesAgo: 41 },
    { action: "workloads.restart", targetType: "workloads", targetId: "build-runner", actor: 1, minutesAgo: 95 },
    { action: "volumes.create", targetType: "volumes", targetId: "pgdata", actor: 1, minutesAgo: 180 },
    { action: "buckets.create", targetType: "buckets", targetId: "backups", actor: 2, minutesAgo: 320 },
    { action: "auth.login_failed", targetType: "session", targetId: "-", actor: 2, minutesAgo: 410 },
    { action: "resource-groups.update", targetType: "resource-groups", targetId: "web-prod", actor: 0, minutesAgo: 780 },
    { action: "workloads.stop", targetType: "workloads", targetId: "staging-db", actor: 1, minutesAgo: 1260 },
    { action: "workloads.delete", targetType: "workloads", targetId: "old-runner", actor: 0, minutesAgo: 1900 },
    { action: "vms.ticket", targetType: "workloads", targetId: "build-runner", actor: 0, minutesAgo: 2400 },
];

const FACET_FILTERS: Record<keyof LogsFacets, [string, (entry: LogEntry) => string | null]> = {
    kinds: ["kind", (entry) => entry.kind],
    classifications: ["classification", (entry) => entry.classification],
    services: ["service", (entry) => entry.service],
    target_types: ["target_type", (entry) => entry.target_type],
    actions: ["action", (entry) => entry.action],
};

const unescapeCef = (value: string) => value.replace(/\\([=\\])/g, "$1");

function parseExtension(text: string): Record<string, string> {
    return Object.fromEntries([...text.matchAll(EXTENSION_PAIR)].map(([, key, value]) => [key, unescapeCef(value)]));
}

function agentResolver(): (sourceId: string) => string {
    const assigned = new Map<string, string>();
    return (sourceId) => {
        if (!assigned.has(sourceId)) assigned.set(sourceId, sampleNodes[assigned.size % sampleNodes.length].id);
        return assigned.get(sourceId) ?? sourceId;
    };
}

function parseCefLine(line: string, timestampMs: number, resolveAgent: (sourceId: string) => string): LogEntry {
    const parts = line.split(UNESCAPED_PIPE);
    const extension = parseExtension(parts.slice(CEF_HEADER_FIELDS).join("|"));
    const timestamp = new Date(timestampMs).toISOString();
    const fields = Object.entries(extension)
        .filter(([key]) => key.startsWith("csfx"))
        .map(([key, value]) => [key.slice("csfx".length), value]);
    return {
        id: extension.externalId,
        service: extension.cs1,
        level: SEVERITY_LEVELS[parts[CEF_HEADER_FIELDS - 1]] ?? "INFO",
        classification: extension.cat,
        message: extension.msg,
        agent_id: extension.cs2 ? resolveAgent(extension.cs2) : null,
        workload_id: null,
        organization_id: null,
        created_at: timestamp,
        kind: "system",
        actor_user_id: null,
        action: null,
        target_type: null,
        target_id: null,
        fields: Object.fromEntries(fields),
        occurrences: Number(extension.cnt ?? 1),
        last_seen_at: timestamp,
        cef: line,
    };
}

function auditEntry(event: (typeof AUDIT_EVENTS)[number], index: number, now: number): LogEntry {
    const timestamp = new Date(now - event.minutesAgo * MINUTE_MS).toISOString();
    return {
        id: `audit-${index}`,
        service: "api-gateway",
        level: event.action.endsWith("failed") ? "WARN" : "INFO",
        classification: "audit",
        message: event.action,
        agent_id: null,
        workload_id: null,
        organization_id: null,
        created_at: timestamp,
        kind: "user",
        actor_user_id: sampleUsers[event.actor].id,
        action: event.action,
        target_type: event.targetType,
        target_id: event.targetId,
        fields: {},
        occurrences: 1,
        last_seen_at: timestamp,
        cef: `CEF:0|CSFX|CSFX Core|0.42.0|${event.action}|${event.action}|3|rt=${Date.parse(timestamp)} cat=audit cs1Label=service cs1=api-gateway act=${event.action}`,
    };
}

const recordedAt = (line: string) => Number(parseExtension(line.split(UNESCAPED_PIPE).slice(CEF_HEADER_FIELDS).join("|")).rt);
const burstGap = (index: number) => (1 + ((index * GAP_SEED) % GAP_MODULUS) ** 2) * (GAP_WAVE_BASE + Math.sin(index / GAP_WAVE_PERIOD));

function spreadTimestamps(count: number, now: number): number[] {
    const gaps = Array.from({ length: count }, (_, index) => burstGap(index));
    const total = gaps.reduce((sum, gap) => sum + gap, 0);
    let elapsed = 0;
    return gaps.map((gap) => {
        elapsed += gap;
        return now - (elapsed / total) * DAY_MS;
    });
}

function buildEntries(): LogEntry[] {
    const now = Date.now();
    const lines = sampleCef
        .split("\n")
        .filter((line) => line.startsWith("CEF:") && recordedAt(line) > MIN_VALID_TIMESTAMP_MS)
        .sort((a, b) => recordedAt(b) - recordedAt(a));
    const timestamps = spreadTimestamps(lines.length, now);
    const resolveAgent = agentResolver();
    const system = lines.map((line, index) => parseCefLine(line, timestamps[index], resolveAgent));
    const audit = AUDIT_EVENTS.map((event, index) => auditEntry(event, index, now));
    return [...system, ...audit].sort((a, b) => Date.parse(b.created_at) - Date.parse(a.created_at));
}

const entries = buildEntries();

function matches(entry: LogEntry, params: URLSearchParams): boolean {
    const time = Date.parse(entry.created_at);
    const needle = params.get("q")?.toLowerCase();
    const filters: [string | null, string | null][] = [
        [params.get("kind"), entry.kind],
        [params.get("agent_id"), entry.agent_id],
    ];
    if (filters.some(([wanted, actual]) => wanted && wanted !== actual)) return false;
    if (needle && !entry.message.toLowerCase().includes(needle)) return false;
    if (time < Date.parse(params.get("from") ?? "") || time > Date.parse(params.get("to") ?? "")) return false;
    return [
        ["level", entry.level],
        ["classification", entry.classification],
        ["service", entry.service],
        ["target_type", entry.target_type],
        ["action", entry.action],
    ].every(([key, actual]) => {
        const allowed = params.get(key ?? "")?.split(",");
        return !allowed?.length || allowed.includes(actual ?? "");
    });
}

function withoutKey(params: URLSearchParams, key: string): URLSearchParams {
    const copy = new URLSearchParams(params);
    copy.delete(key);
    return copy;
}

function countBy(source: LogEntry[], pick: (entry: LogEntry) => string | null): FacetCount[] {
    const counts = new Map<string, number>();
    for (const entry of source) {
        const value = pick(entry);
        if (value) counts.set(value, (counts.get(value) ?? 0) + 1);
    }
    return [...counts].map(([value, count]) => ({ value, count })).sort((a, b) => b.count - a.count);
}

function listLogs(url: URL): LogsResponse {
    const limit = Number(url.searchParams.get("limit") ?? DEFAULT_LIMIT);
    const offset = Number(url.searchParams.get("offset") ?? 0);
    const matching = entries.filter((entry) => matches(entry, url.searchParams));
    return { entries: matching.slice(offset, offset + limit), total: matching.length, has_more: offset + limit < matching.length };
}

function logsFacets(url: URL): LogsFacets {
    const facetFor = (facet: keyof LogsFacets) => {
        const [key, pick] = FACET_FILTERS[facet];
        return countBy(entries.filter((entry) => matches(entry, withoutKey(url.searchParams, key))), pick);
    };
    return { kinds: facetFor("kinds"), classifications: facetFor("classifications"), services: facetFor("services"), target_types: facetFor("target_types"), actions: facetFor("actions") };
}

function logsTrend(url: URL): LogsTrendPoint[] {
    const matching = entries.filter((entry) => matches(entry, url.searchParams));
    const end = Date.parse(url.searchParams.get("to") ?? "") || Date.now();
    const start = Date.parse(url.searchParams.get("from") ?? "") || end - DAY_MS;
    const size = (end - start) / TREND_BUCKETS;
    const buckets: LogsTrendPoint[] = Array.from({ length: TREND_BUCKETS }, (_, index) => ({ start: new Date(start + index * size).toISOString(), count: 0, levels: {} }));
    for (const entry of matching) {
        const bucket = buckets[Math.min(TREND_BUCKETS - 1, Math.floor((Date.parse(entry.created_at) - start) / size))];
        if (!bucket?.levels) continue;
        bucket.count += 1;
        bucket.levels[entry.level] = (bucket.levels[entry.level] ?? 0) + 1;
    }
    return buckets;
}

export const logsRoutes: Record<string, unknown> = {
    "/logs": listLogs,
    "/logs/facets": logsFacets,
    "/logs/trend": logsTrend,
    "/logs/export": entries.map((entry) => entry.cef).join("\n"),
    "/admin/settings/logs-retention": { retention_days: 30 },
    "/organization/users": sampleUsers,
};
