import { GROUP_ID, NODE_ID, sampleBuckets, sampleGroups, sampleVolumes, sampleWorkloads } from "./resource-group-fixtures";
import { clusterRoutes, sampleNodes } from "./cluster-fixtures";
import { workloadStreamRoutes } from "./workload-streams";

const API_PREFIX = "/api";
const CURRENT_VERSION = "0.42.0";
const LATEST_VERSION = "0.43.0";

export const storyApiRoutes: Record<string, unknown> = {
    "/resource-groups": sampleGroups,
    "/organization": { id: "org-1", name: "Acme" },
    "/system/update/status": { current_version: CURRENT_VERSION, desired_version: null, build_status: null, last_result: null, paused: false },
    "/system/releases": {
        current_version: CURRENT_VERSION,
        update_available: true,
        latest_update: LATEST_VERSION,
        releases: [{ version: LATEST_VERSION, tag: `v${LATEST_VERSION}`, prerelease: false, html_url: "", name: null, is_current: false, is_newer: true }],
    },
    "/workloads": sampleWorkloads,
    "/volumes": sampleVolumes,
    "/buckets": sampleBuckets,
    [`/agents/${NODE_ID}`]: sampleNodes[0],
    [`/resource-groups/${GROUP_ID}`]: sampleGroups[0],
    ...clusterRoutes,
    ...workloadStreamRoutes(sampleWorkloads),
};

function requestUrl(input: RequestInfo | URL): URL {
    return new URL(input instanceof Request ? input.url : String(input), location.origin);
}

export function mockApi(routes: Record<string, unknown> = storyApiRoutes): () => void {
    const original = globalThis.fetch;
    globalThis.fetch = async (input, init) => {
        const url = requestUrl(input);
        if (url.origin !== location.origin || !url.pathname.startsWith(`${API_PREFIX}/`)) return original(input, init);
        const path = url.pathname.slice(API_PREFIX.length);
        if (!(path in routes)) return Response.json({ error: `No story mock for ${path}` }, { status: 404 });
        const entry = routes[path];
        const body = typeof entry === "function" ? entry(url) : entry;
        return typeof body === "string" ? new Response(body) : Response.json(body);
    };
    return () => {
        globalThis.fetch = original;
    };
}
