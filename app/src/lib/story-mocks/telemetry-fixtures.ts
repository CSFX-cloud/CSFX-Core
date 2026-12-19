import type { EndpointLatency, LatencyOverview, LatencyPoint, Span, TraceDetail, TraceList } from "$lib/api/telemetry";

type SpanTemplate = {
    service: string;
    name: string;
    kind: Span["kind"];
    start: number;
    share: number;
    attributes?: Record<string, string>;
    fails?: boolean;
    children?: SpanTemplate[];
};

type TraceTemplate = { baseMs: number; errorEvery: number; errorStatus: number; okStatus: number; root: SpanTemplate };

const BUCKETS = 48;
const DAY_MS = 86_400_000;
const TRACE_COUNT = 160;
const TRACE_SPACING_MS = 9 * 60_000;
const P95_FACTOR = 3.2;
const P99_FACTOR = 6.1;
const INCIDENT_BUCKETS = [33, 34, 35, 36];
const INCIDENT_FACTOR = 2.6;
const SLOW_EVERY = 17;
const SLOW_FACTOR = 4.2;
const HASH_PRIME = 2_654_435_761;
const PERCENTILE_95 = 0.95;

const ENDPOINTS: Omit<EndpointLatency, "p95_ms" | "p99_ms">[] = [
    { service: "nginx-frontend", method: "GET", route: "/", requests: 182_400, errors: 120, p50_ms: 18 },
    { service: "nginx-frontend", method: "GET", route: "/assets/*", requests: 640_220, errors: 0, p50_ms: 4 },
    { service: "api-backend", method: "GET", route: "/api/products", requests: 96_310, errors: 210, p50_ms: 42 },
    { service: "api-backend", method: "GET", route: "/api/products/:id", requests: 71_904, errors: 190, p50_ms: 35 },
    { service: "api-backend", method: "POST", route: "/api/cart", requests: 18_722, errors: 150, p50_ms: 88 },
    { service: "api-backend", method: "POST", route: "/api/checkout", requests: 4_211, errors: 131, p50_ms: 240 },
    { service: "api-backend", method: "GET", route: "/api/orders", requests: 9_880, errors: 40, p50_ms: 120 },
    { service: "payments-api", method: "POST", route: "/v1/charges", requests: 3_902, errors: 86, p50_ms: 410 },
    { service: "auth-service", method: "POST", route: "/oauth/token", requests: 22_340, errors: 268, p50_ms: 61 },
    { service: "search", method: "GET", route: "/search", requests: 41_000, errors: 205, p50_ms: 150 },
];

const db = (statement: string, start: number, share: number, fails = false): SpanTemplate => ({
    service: "postgres",
    name: statement,
    kind: "client",
    start,
    share,
    fails,
    attributes: { "db.system": "postgresql", "db.statement": statement },
});

const cache = (command: string, start: number, share: number): SpanTemplate => ({
    service: "redis-cache",
    name: command,
    kind: "client",
    start,
    share,
    attributes: { "db.system": "redis", "db.statement": command },
});

const http = (service: string, method: string, route: string, start: number, share: number, children: SpanTemplate[], fails = false): SpanTemplate => ({
    service,
    name: `${method} ${route}`,
    kind: "server",
    start,
    share,
    fails,
    attributes: { "http.request.method": method, "http.route": route, "server.address": service, "csfx.resource_group": "web-prod" },
    children,
});

const call = (from: string, target: string, method: string, route: string, start: number, share: number, children: SpanTemplate[], fails = false): SpanTemplate => ({
    service: from,
    name: `${method} http://${target}${route}`,
    kind: "client",
    start,
    share,
    fails,
    attributes: { "http.request.method": method, "url.full": `http://${target}${route}?session=***`, "server.address": target, "http.request.header.authorization": "[redacted]" },
    children: [http(target, method, route, 0.04, 0.92, children, fails)],
});

const step = (service: string, name: string, start: number, share: number, children: SpanTemplate[] = [], fails = false): SpanTemplate => ({
    service,
    name,
    kind: "internal",
    start,
    share,
    fails,
    attributes: { "code.namespace": `${service}::${name.split(" ")[0]}` },
    children,
});

const middleware = (service: string, start: number, share: number, children: SpanTemplate[]): SpanTemplate => step(service, "middleware.session", start, share, children);

const bootstrap = (service: string): SpanTemplate => step(service, "app.bootstrap", 0, 0.03);

const edge = (method: string, route: string, child: SpanTemplate): SpanTemplate => http("nginx-frontend", method, route, 0, 1, [step("nginx-frontend", "tls.handshake", 0, 0.01), child]);

const TEMPLATES: TraceTemplate[] = [
    {
        baseMs: 520,
        errorEvery: 6,
        errorStatus: 502,
        okStatus: 201,
        root: edge("POST", "/api/checkout", http("api-backend", "POST", "/api/checkout", 0.015, 0.97, [
            bootstrap("api-backend"),
            middleware("api-backend", 0.03, 0.07, [
                call("api-backend", "auth-service", "POST", "/oauth/introspect", 0.05, 0.8, [cache("GET session:7f3a", 0.1, 0.4), db("SELECT scopes FROM tokens WHERE id = $1", 0.55, 0.35)]),
            ]),
            step("api-backend", "checkout.validate", 0.11, 0.1, [cache("GET cart:7f3a", 0.05, 0.2), db("SELECT * FROM products WHERE id = ANY($1)", 0.3, 0.6)]),
            step("api-backend", "checkout.payment", 0.22, 0.6, [
                call("api-backend", "payments-api", "POST", "/v1/charges", 0.02, 0.95, [
                    bootstrap("payments-api"),
                    db("SELECT * FROM customers WHERE id = $1", 0.05, 0.1),
                    step("payments-api", "provider.authorize", 0.18, 0.6, [], true),
                    db("INSERT INTO charges VALUES ($1, $2, $3)", 0.8, 0.15),
                ], true),
            ], true),
            step("api-backend", "order.create", 0.84, 0.09, [db("INSERT INTO orders VALUES ($1, $2)", 0.1, 0.5), db("UPDATE sessions SET payload = $1 WHERE id = $2", 0.65, 0.3)]),
            { service: "api-backend", name: "publish order.created", kind: "producer", start: 0.94, share: 0.03, attributes: { "messaging.system": "nats", "messaging.destination": "orders" } },
            step("api-backend", "cart.clear", 0.97, 0.025, [cache("DEL cart:7f3a", 0.2, 0.6)]),
        ])),
    },
    {
        baseMs: 64,
        errorEvery: 0,
        errorStatus: 500,
        okStatus: 200,
        root: edge("GET", "/api/products", http("api-backend", "GET", "/api/products", 0.03, 0.94, [
            bootstrap("api-backend"),
            middleware("api-backend", 0.04, 0.05, [cache("GET session:41bc", 0.1, 0.7)]),
            cache("GET products:page:1", 0.1, 0.05),
            db("SELECT id, name, price FROM products ORDER BY rank LIMIT 50", 0.16, 0.66),
            cache("SET products:page:1", 0.85, 0.05),
        ])),
    },
    {
        baseMs: 26,
        errorEvery: 0,
        errorStatus: 500,
        okStatus: 200,
        root: edge("GET", "/api/products/:id", http("api-backend", "GET", "/api/products/:id", 0.05, 0.9, [bootstrap("api-backend"), cache("GET product:4821", 0.1, 0.35)])),
    },
    {
        baseMs: 190,
        errorEvery: 11,
        errorStatus: 504,
        okStatus: 200,
        root: edge("GET", "/search", http("search", "GET", "/search", 0.02, 0.96, [
            step("search", "query.parse", 0.01, 0.03),
            db("SELECT * FROM products WHERE tsv @@ plainto_tsquery($1)", 0.05, 0.8, true),
            step("search", "results.rank", 0.86, 0.12),
        ])),
    },
    {
        baseMs: 72,
        errorEvery: 9,
        errorStatus: 401,
        okStatus: 200,
        root: edge("POST", "/oauth/token", http("auth-service", "POST", "/oauth/token", 0.02, 0.95, [
            db("SELECT id, password_hash FROM users WHERE email = $1", 0.05, 0.3),
            step("auth-service", "argon2.verify", 0.38, 0.48, [], true),
            cache("SET session:9c21", 0.9, 0.06),
        ])),
    },
    {
        baseMs: 110,
        errorEvery: 0,
        errorStatus: 500,
        okStatus: 200,
        root: edge("POST", "/api/cart", http("api-backend", "POST", "/api/cart", 0.03, 0.94, [
            bootstrap("api-backend"),
            middleware("api-backend", 0.04, 0.08, [cache("GET session:7f3a", 0.1, 0.7)]),
            db("SELECT price, stock FROM products WHERE id = $1", 0.14, 0.3),
            cache("HSET cart:7f3a 4821 1", 0.5, 0.08),
            call("api-backend", "search", "POST", "/recommendations", 0.6, 0.36, [db("SELECT * FROM related_products WHERE product_id = $1", 0.1, 0.8)]),
        ])),
    },
    {
        baseMs: 150,
        errorEvery: 0,
        errorStatus: 500,
        okStatus: 200,
        root: edge("GET", "/api/orders", http("api-backend", "GET", "/api/orders", 0.03, 0.94, [
            bootstrap("api-backend"),
            middleware("api-backend", 0.04, 0.06, [cache("GET session:41bc", 0.1, 0.7)]),
            db("SELECT * FROM orders WHERE customer_id = $1 ORDER BY created_at DESC", 0.12, 0.55),
            call("api-backend", "payments-api", "GET", "/v1/charges", 0.7, 0.26, [db("SELECT status FROM charges WHERE order_id = ANY($1)", 0.1, 0.8)]),
        ])),
    },
];

const traceId = (index: number) =>
    [1, 2, 3, 4].map((part) => (((index + 1) * HASH_PRIME * part) >>> 0).toString(16).padStart(8, "0")).join("");

const jitter = (index: number) => 0.6 + (((index + 1) * 7919) % 100) / 80 + (index % SLOW_EVERY === 0 ? SLOW_FACTOR : 0);

function buildSpans(template: SpanTemplate, id: string, offset: number, duration: number, parent: string | null, failing: boolean, spans: Span[]) {
    const spanId = `${id.slice(0, 8)}${spans.length.toString(16).padStart(8, "0")}`;
    const error = failing && Boolean(template.fails);
    spans.push({ span_id: spanId, parent_span_id: parent, service: template.service, name: template.name, kind: template.kind, offset_ms: offset, duration_ms: duration, error, attributes: template.attributes ?? {} });
    for (const child of template.children ?? []) {
        buildSpans(child, id, offset + child.start * duration, child.share * duration, spanId, failing, spans);
    }
}

function buildTrace(index: number, now: number): TraceDetail {
    const template = TEMPLATES[(index * 3 + (index >> 2)) % TEMPLATES.length];
    const failing = template.errorEvery > 0 && index % template.errorEvery === 0;
    const duration = template.baseMs * jitter(index);
    const id = traceId(index);
    const spans: Span[] = [];
    buildSpans(template.root, id, 0, duration, null, failing, spans);
    const error = spans.some((span) => span.error);
    if (error) spans[0].error = true;
    return {
        trace_id: id,
        root_service: template.root.service,
        root_name: template.root.name,
        status_code: error ? template.errorStatus : template.okStatus,
        duration_ms: duration,
        span_count: spans.length,
        error,
        started_at: new Date(now - index * TRACE_SPACING_MS).toISOString(),
        spans,
    };
}

const sampleTraces = Array.from({ length: TRACE_COUNT }, (_, index) => buildTrace(index, Date.now()));
const sampleServices = [...new Set(sampleTraces.flatMap((trace) => trace.spans.map((span) => span.service)))].sort();

function windowMs(url: URL): number {
    const from = url.searchParams.get("from");
    return from ? Math.max(1, Date.now() - Date.parse(from)) : DAY_MS;
}

function matchingEndpoints(url: URL): EndpointLatency[] {
    const service = url.searchParams.get("service");
    const needle = (url.searchParams.get("q") ?? "").toLowerCase();
    const scale = windowMs(url) / DAY_MS;
    return ENDPOINTS.filter((endpoint) => (!service || endpoint.service === service) && endpoint.route.toLowerCase().includes(needle)).map((endpoint) => ({
        ...endpoint,
        requests: Math.round(endpoint.requests * scale),
        errors: Math.round(endpoint.errors * scale),
        p95_ms: endpoint.p50_ms * P95_FACTOR,
        p99_ms: endpoint.p50_ms * P99_FACTOR,
    }));
}

function latencySeries(endpoints: EndpointLatency[], window: number): LatencyPoint[] {
    const requests = endpoints.reduce((sum, endpoint) => sum + endpoint.requests, 0);
    const errors = endpoints.reduce((sum, endpoint) => sum + endpoint.errors, 0);
    const base = requests > 0 ? endpoints.reduce((sum, endpoint) => sum + endpoint.p50_ms * endpoint.requests, 0) / requests : 0;
    const step = window / BUCKETS;
    return Array.from({ length: BUCKETS }, (_, index) => {
        const factor = (1 + 0.22 * Math.sin(index / 4)) * (INCIDENT_BUCKETS.includes(index) ? INCIDENT_FACTOR : 1);
        const load = 0.75 + 0.25 * Math.sin(index / 7);
        return {
            start: new Date(Date.now() - window + index * step).toISOString(),
            p50_ms: base * factor,
            p95_ms: base * factor * P95_FACTOR,
            p99_ms: base * factor * P99_FACTOR,
            requests: Math.round((requests / BUCKETS) * load),
            errors: Math.round((errors / BUCKETS) * load * (INCIDENT_BUCKETS.includes(index) ? INCIDENT_FACTOR : 1)),
        };
    });
}

function latencyOverview(url: URL): LatencyOverview {
    const endpoints = matchingEndpoints(url);
    return { services: [...new Set(ENDPOINTS.map((endpoint) => endpoint.service))].sort(), series: latencySeries(endpoints, windowMs(url)), endpoints };
}

function traceMatches(trace: TraceDetail, params: URLSearchParams, since: number): boolean {
    const service = params.get("service");
    const needle = (params.get("q") ?? "").toLowerCase();
    const minimum = Number(params.get("min_duration_ms") ?? 0);
    if (Date.parse(trace.started_at) < since || trace.duration_ms < minimum) return false;
    if (params.get("errors_only") === "true" && !trace.error) return false;
    if (service && !trace.spans.some((span) => span.service === service)) return false;
    return !needle || trace.trace_id.startsWith(needle) || trace.spans.some((span) => span.name.toLowerCase().includes(needle));
}

function traceList(url: URL): TraceList {
    const params = url.searchParams;
    const matching = sampleTraces.filter((trace) => traceMatches(trace, params, Date.now() - windowMs(url)));
    const offset = Number(params.get("offset") ?? 0);
    const limit = Number(params.get("limit") ?? matching.length);
    const durations = matching.map((trace) => trace.duration_ms).sort((a, b) => a - b);
    return {
        services: sampleServices,
        traces: matching.slice(offset, offset + limit).map(({ spans: _spans, ...summary }) => summary),
        total: matching.length,
        error_count: matching.filter((trace) => trace.error).length,
        p95_ms: durations[Math.floor(durations.length * PERCENTILE_95)] ?? 0,
    };
}

export const telemetryRoutes: Record<string, unknown> = {
    "/telemetry/latency": latencyOverview,
    "/telemetry/traces": traceList,
    ...Object.fromEntries(sampleTraces.map((trace) => [`/telemetry/traces/${trace.trace_id}`, trace])),
};
