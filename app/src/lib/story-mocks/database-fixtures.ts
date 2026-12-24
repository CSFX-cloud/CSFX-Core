import type { DatabaseSchema, ManagedDatabase } from "$lib/api/databases";
import type { Workload } from "$lib/api/resource-groups";
import { databaseRoute } from "../../../dev/mock-databases.mjs";
import { storyApiRoutes } from "./api-mock";
import { GROUP_ID, sampleWorkloads } from "./resource-group-fixtures";

const MOCK_GROUP_ID = "g1";
const GIB = 1024 ** 3;
const OPERATIONS = ["", "/status", "/schema", "/rows", "/query", "/insights", "/credentials", "/credentials/rotate", "/switchover", "/backups"];

export const DATABASE_ID = "db-orders";
export const DATABASES_PATH = `/resource-groups/${GROUP_ID}/databases`;
export const DATABASE_PATH = `${DATABASES_PATH}/${DATABASE_ID}`;

function respond(url: URL, init?: RequestInit): unknown {
    const path = url.pathname.replace(GROUP_ID, MOCK_GROUP_ID);
    let result: unknown = null;
    const send = (_response: unknown, _status: number, body: unknown) => (result = body);
    const body = init?.body ? JSON.parse(String(init.body)) : {};
    databaseRoute(init?.method ?? "GET", path, send)?.(body, null, url.searchParams);
    return result;
}

const nodes = [0, 1, 2].map((index): Workload => ({
    ...sampleWorkloads[0],
    id: `orders-n${index}`,
    name: `orders-${index}`,
    managed_service_id: DATABASE_ID,
    cpu_millicores: 1000,
    memory_bytes: 2 * GIB,
    cpu_usage_percent: 18 + index * 6,
    memory_usage_bytes: (0.9 + index * 0.1) * GIB,
}));

export const databaseRoutes: Record<string, unknown> = {
    ...storyApiRoutes,
    [`/resource-groups/${GROUP_ID}/workloads`]: [...sampleWorkloads, ...nodes],
    [DATABASES_PATH]: respond,
    [`${DATABASES_PATH}/versions`]: respond,
    ...Object.fromEntries(OPERATIONS.map((operation) => [`${DATABASE_PATH}${operation}`, respond])),
};

export const emptySchema: DatabaseSchema = { tables: [], relations: [], truncated: false };

export function databaseWith(changes: Partial<ManagedDatabase>): Record<string, unknown> {
    const patched = (url: URL, init?: RequestInit) => ({ ...(respond(url, init) as ManagedDatabase), ...changes });
    return { ...databaseRoutes, [DATABASE_PATH]: patched };
}
