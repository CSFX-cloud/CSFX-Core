import type {
    FunctionInvocation,
    FunctionJob,
    FunctionMetrics,
    FunctionQuota,
    FunctionSchedule,
    FunctionSource,
    FunctionVersion,
    InvokeResult,
    ServerlessFunction,
} from "../api/functions";

export const FUNCTION_ID = "5f0c8c1e-7d41-4f0a-9a55-1c2d3e4f5a6b";

const CREATED = "2026-12-01T09:12:00Z";
const HOUR_MS = 3_600_000;
const SERIES_POINTS = 48;
const SERIES_HOURS = 24;

export const sampleFunction = (groupId: string, overrides: Partial<ServerlessFunction> = {}): ServerlessFunction => ({
    id: FUNCTION_ID,
    resource_group_id: groupId,
    name: "send-invoice",
    runtime: "nodejs",
    handler: "index.handler",
    memory_mib: 256,
    timeout_seconds: 30,
    min_instances: 0,
    max_instances: 10,
    env_vars: { MAIL_FROM: "********", MAIL_KEY: "vault://kv-prod/mail-key" },
    current_version_id: "version-2",
    created_at: CREATED,
    updated_at: CREATED,
    ...overrides,
});

const versions: FunctionVersion[] = [
    { id: "version-2", number: 2, image: "docker.io/library/node:24-slim", size_bytes: 482_113, created_at: "2026-12-04T10:30:00Z", active: true },
    { id: "version-1", number: 1, image: "docker.io/library/node:24-slim", size_bytes: 479_020, created_at: CREATED, active: false },
];

const metrics: FunctionMetrics = {
    hours: SERIES_HOURS,
    totals: { invocations: 1284, errors: 17, throttled: 2, cold_starts: 41, average_ms: 86.4, p95_ms: 412, gb_seconds: 27.7 },
    series: Array.from({ length: SERIES_POINTS }, (_, index) => ({
        start: new Date(Date.parse(CREATED) + (index * HOUR_MS * SERIES_HOURS) / SERIES_POINTS).toISOString(),
        invocations: Math.round(26 + 20 * Math.sin(index / 6)),
        errors: index % 9 === 0 ? 3 : 0,
        average_ms: 80 + (index % 5) * 6,
    })),
};

const invocation = (overrides: Partial<FunctionInvocation>): FunctionInvocation => ({
    id: "invocation-1",
    version_id: "version-2",
    job_id: null,
    source: "http",
    method: "POST",
    path: "/invoices",
    status_code: 200,
    error: null,
    cold_start: false,
    duration_ms: 74,
    memory_mib: 256,
    log: "invoice 4711 sent",
    started_at: "2026-12-04T11:02:10.120Z",
    ...overrides,
});

const invocations: FunctionInvocation[] = [
    invocation({}),
    invocation({ id: "invocation-2", source: "schedule", path: "/nightly", cold_start: true, duration_ms: 1840, started_at: "2026-12-04T06:00:01Z" }),
    invocation({ id: "invocation-3", source: "async", status_code: 504, error: "the function did not answer within 30 seconds", duration_ms: 30_000, log: "connecting to mail server", started_at: "2026-12-04T05:41:00Z" }),
];

const schedules: FunctionSchedule[] = [
    { id: "schedule-1", expression: "0 6 * * 1-5", enabled: true, method: "POST", path: "/nightly", headers: {}, body: "", next_run_at: "2026-12-07T06:00:00Z", last_run_at: "2026-12-04T06:00:00Z" },
];

const jobs: FunctionJob[] = [
    { id: "job-2", source: "schedule", status: "queued", attempts: 0, due_at: CREATED, last_error: null, created_at: "2026-12-04T11:00:00Z" },
    { id: "job-1", source: "async", status: "dead", attempts: 3, due_at: CREATED, last_error: "the function did not answer within 30 seconds", created_at: "2026-12-04T05:38:00Z" },
];

export const sampleSource: FunctionSource = {
    files: [
        {
            path: "index.mjs",
            content: `import { sendMail } from "./lib/mail.mjs";

export async function handler(event) {
    const { invoice } = JSON.parse(event.body);
    await sendMail(process.env.MAIL_FROM, invoice);
    console.log(\`invoice \${invoice} sent\`);
    return { sent: true };
}
`,
        },
        { path: "package.json", content: '{\n    "dependencies": { "nodemailer": "^7.0.0" }\n}\n' },
        { path: "lib/mail.mjs", content: 'import nodemailer from "nodemailer";\n\nexport async function sendMail(from, invoice) {\n    return nodemailer.createTransport().sendMail({ from, subject: `Invoice ${invoice}` });\n}\n' },
    ],
    other_files: 214,
};

export const sampleInvokeResult: InvokeResult = {
    request_id: "request-1",
    status: 200,
    headers: { "content-type": "application/json" },
    body: '{"sent":true}',
    is_base64: false,
    logs: "invoice 4711 sent",
    cold_start: true,
    duration_ms: 1840,
};

export const sampleQuota: FunctionQuota = { max_functions: 50, max_memory_mib: 65_536, used: { functions: 1, memory_mib: 2560 } };

export function functionRoutes(groupId: string): Record<string, unknown> {
    const group = `/resource-groups/${groupId}`;
    const path = `${group}/functions/${FUNCTION_ID}`;
    return {
        [`${group}/functions`]: [sampleFunction(groupId)],
        [`${group}/function-quota`]: sampleQuota,
        [`${group}/ingress`]: [],
        [path]: sampleFunction(groupId),
        [`${path}/versions`]: versions,
        [`${path}/versions/version-2/source`]: sampleSource,
        [`${path}/metrics`]: metrics,
        [`${path}/invocations`]: invocations,
        [`${path}/schedules`]: schedules,
        [`${path}/jobs`]: jobs,
        [`${path}/invoke`]: sampleInvokeResult,
    };
}
