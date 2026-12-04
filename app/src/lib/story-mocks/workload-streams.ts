import type { Workload } from "$lib/api/resource-groups";

const PROMPT = "/ # ";
const LOG_LINES = [
    "2026-12-03T18:18:02Z [INFO] starting worker processes pid=1",
    "2026-12-03T18:18:02Z [INFO] listening on 0.0.0.0:80",
    "2026-12-03T18:18:09Z [INFO] GET /healthz 200 1ms",
    "2026-12-03T18:18:14Z [INFO] GET /api/items 200 12ms",
    "2026-12-03T18:18:21Z [WARN] upstream response slow upstream=api-backend:8080 elapsed=1.8s",
    "2026-12-03T18:18:27Z [INFO] GET /api/items 200 14ms",
    "2026-12-03T18:18:33Z [ERROR] connect() failed (111: Connection refused) upstream=cache:6379",
    "2026-12-03T18:18:34Z [INFO] retrying upstream connection attempt=2",
    "2026-12-03T18:18:36Z [INFO] upstream connection restored upstream=cache:6379",
    "2026-12-03T18:18:41Z [INFO] GET /healthz 200 1ms",
];

class StorySocket {
    binaryType = "arraybuffer";
    onmessage: ((event: { data: string }) => void) | null = null;
    onerror: (() => void) | null = null;
    onclose: (() => void) | null = null;

    constructor() {
        setTimeout(() => this.emit(PROMPT));
    }

    send(data: string) {
        this.emit(data === "\r" ? `\r\n${PROMPT}` : data);
    }

    close() {
        this.onclose = null;
    }

    private emit(data: string) {
        this.onmessage?.({ data });
    }
}

export function workloadStreamRoutes(workloads: Workload[]): Record<string, unknown> {
    return Object.fromEntries(
        workloads.flatMap((workload) => [
            [`/workloads/${workload.id}/logs`, `${LOG_LINES.join("\n")}\n`],
            [`/workloads/${workload.id}/exec/ticket`, { ticket: "story" }],
            [`/workloads/${workload.id}/serial/ticket`, { ticket: "story" }],
            [`/workloads/${workload.id}/vnc/ticket`, { ticket: "story" }],
        ]),
    );
}

export function mockWorkloadSocket(): () => void {
    const original = globalThis.WebSocket;
    globalThis.WebSocket = new Proxy(original, {
        construct: (target, args) => (/\/(exec|serial)\b/.test(String(args[0])) ? (new StorySocket() as unknown as WebSocket) : new target(args[0], args[1])),
    });
    return () => {
        globalThis.WebSocket = original;
    };
}
