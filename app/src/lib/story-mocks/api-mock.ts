import { GROUP_ID, sampleBuckets, sampleGroups, sampleVolumes, sampleWorkloads } from "./resource-group-fixtures";
import { clusterRoutes } from "./cluster-fixtures";
import { nodeDetailRoutes } from "./node-detail-fixtures";
import { settingsRoutes } from "./settings-fixtures";
import { workloadStreamRoutes } from "./workload-streams";

const API_PREFIX = "/api";
export const storyApiRoutes: Record<string, unknown> = {
    "/resource-groups": sampleGroups,
    "/organization": { id: "org-1", name: "Acme" },
    "/workloads": sampleWorkloads,
    "/volumes": sampleVolumes,
    "/buckets": sampleBuckets,
    [`/resource-groups/${GROUP_ID}`]: sampleGroups[0],
    ...clusterRoutes,
    ...nodeDetailRoutes(),
    ...settingsRoutes,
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
