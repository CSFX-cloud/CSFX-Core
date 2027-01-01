const GIB = 1024 ** 3;
const HOUR = 3_600_000;
const ago = (hours) => new Date(Date.now() - hours * HOUR).toISOString();

function newDatabase(groupId, request) {
    const nodes = Array.from({ length: request.replicas + 1 }, (_, index) => ({ id: `${request.name}-n${index}`, name: `${request.name}-${index}`, status: "running", agent_id: "n1" }));
    return {
        id: `db-${request.name}`, version: "17", database: "app", owner: "app", retirement: null, ...request,
        restore: request.restore ?? null, status: "running", status_reason: null, host: `${request.name}.${groupId}.db.csfx.internal`,
        address: "10.101.0.240", primary_port: 5432, replica_port: 5433, nodes, created_at: ago(200).replace("Z", ""),
    };
}

const DATABASES = [
    newDatabase("g1", { name: "orders", tier: "ha", replicas: 2, cpu_millicores: 1000, memory_bytes: 2 * GIB, disk_gb: 20, synchronous: false, pooler: true, backup_retention_days: 7 }),
];
let leader = "orders-0";
const manualBackups = [];

const column = (name, type, primary_key = false, nullable = false, default_value = null) => ({ name, type, nullable, default_value, primary_key });
const key = () => column("id", "bigint", true, false, "nextval('id_seq'::regclass)");
const table = (id, name, rows, columns) => ({
    id, schema: "public", name, is_view: false, estimated_rows: rows, total_bytes: 8192 + rows * 180, columns,
    indexes: [{ name: `${name}_pkey`, definition: `CREATE UNIQUE INDEX ${name}_pkey ON public.${name} USING btree (id)`, bytes: 8192 + rows * 20, is_unique: true }],
});
const relation = (id, source, target, column) => ({ id, name: `fk_${id}_${column}`, source, target, source_columns: [column], target_columns: ["id"] });

const SCHEMA = {
    truncated: false,
    tables: [
        table(1, "customers", 12_400, [key(), column("email", "text"), column("created_at", "timestamp with time zone", false, false, "now()")]),
        table(2, "categories", 40, [key(), column("parent_id", "bigint", false, true), column("name", "text")]),
        table(3, "products", 3_100, [key(), column("category_id", "bigint"), column("title", "text"), column("price", "numeric(10,2)"), column("embedding", "vector(1536)", false, true)]),
        table(4, "orders", 88_000, [key(), column("customer_id", "bigint"), column("status", "text", false, false, "'new'::text"), column("placed_at", "timestamp with time zone")]),
        table(5, "order_items", 240_000, [key(), column("order_id", "bigint"), column("product_id", "bigint"), column("quantity", "integer")]),
        table(6, "invoices", 86_000, [key(), column("order_id", "bigint"), column("total", "numeric(10,2)")]),
    ],
    relations: [relation(1, 2, 2, "parent_id"), relation(2, 3, 2, "category_id"), relation(3, 4, 1, "customer_id"), relation(4, 5, 4, "order_id"), relation(5, 5, 3, "product_id"), relation(6, 6, 4, "order_id")],
};

const INSIGHTS = {
    activity: { connections: 14, max_connections: 100, cache_hit_ratio: 0.994, commits: 120_400, rollbacks: 31, deadlocks: 0, temp_bytes: 0, waiting: 0, longest_transaction_seconds: 2 },
    queries: [
        { id: "1", query: "SELECT * FROM order_items WHERE product_id = $1", calls: 41_200, rows: 180_000, total_ms: 912_000, mean_ms: 22.1, share: 0.61, cache_hit_ratio: 0.97 },
        { id: "2", query: "UPDATE orders SET status = $1 WHERE id = $2", calls: 9_300, rows: 9_300, total_ms: 11_000, mean_ms: 1.2, share: 0.07, cache_hit_ratio: 0.99 },
    ],
    advice: [
        { kind: "unindexed_foreign_key", object: "public.order_items", detail: "product_id", statement: "CREATE INDEX CONCURRENTLY ON public.order_items (product_id);" },
        { kind: "dead_rows", object: "public.orders", detail: "21400 dead rows", statement: "VACUUM (ANALYZE) public.orders;" },
    ],
};

function loadCounters() {
    const seconds = Date.now() / 1000 - 1_790_000_000;
    const wave = (rate, period) => Math.round(rate * (seconds + (period / 3) * Math.sin(seconds / period)));
    return { rows_read: wave(1_400, 7), rows_written: wave(210, 5), queries: wave(90, 6), query_ms: wave(160, 4) };
}

function status(database) {
    const backup = (label, type, hours) => ({ label, type, started_at: ago(hours + 0.1), finished_at: ago(hours), database_bytes: 96_000_000, stored_bytes: type === "full" ? 31_000_000 : 2_400_000, failed: false });
    return {
        node: leader, leader, synchronous: database.synchronous,
        members: database.nodes.map(({ name }) => ({ name, role: name === leader ? "leader" : "replica", state: name === leader ? "running" : "streaming", timeline: 2, lag_bytes: name === leader ? null : 0 })),
        database: { database_bytes: 96_000_000, last_archived_at: ago(0.05), last_archive_failure_at: null, archive_failing: false, load: loadCounters() },
        backups: { enabled: true, running: false, error: null, items: [...manualBackups, backup("20261224-020000F_1D", "diff", 9), backup("20261223-020000F", "full", 33)] },
    };
}

const SAMPLES = {
    email: (row) => `customer${row}@example.com`, name: (row) => ["Books", "Games", "Garden", "Kitchen", "Office"][row % 5], title: (row) => `Product ${row}`,
    status: (row) => ["new", "paid", "shipped"][row % 3], price: (row) => (row * 3.5 + 4).toFixed(2), total: (row) => (row * 12.4 + 9).toFixed(2),
    quantity: (row) => String((row % 4) + 1), embedding: () => null, parent_id: (row) => (row % 3 ? String(row % 3) : null),
};

function sampleRows(found, offset) {
    const value = (column, row) => {
        if (column === "id") return String(row);
        if (SAMPLES[column]) return SAMPLES[column](row);
        return column.endsWith("_id") ? String((row * 7) % 40 + 1) : `2026-12-${String((row % 24) + 1).padStart(2, "0")} 09:${String(row % 60).padStart(2, "0")}:00+00`;
    };
    return Array.from({ length: Math.min(100, found.estimated_rows - offset) }, (_, index) => found.columns.map(({ name }) => value(name, offset + index + 1)));
}

function rows(search) {
    const found = SCHEMA.tables.find((item) => item.name === search.get("table"));
    const offset = Number(search.get("offset") ?? 0);
    return { columns: found.columns.map(({ name }) => name), rows: sampleRows(found, offset), has_more: offset + 100 < found.estimated_rows };
}

function runSql({ sql }) {
    const name = sql.match(/from\s+(?:"?public"?\.)?"?(\w+)"?/i)?.[1];
    if (!/^\s*(select|with)/i.test(sql)) return { columns: [], rows: [], truncated: false, message: sql.trim().split(/\s+/).slice(0, 2).join(" ").toUpperCase(), duration_ms: 6 };
    if (name === "pg_stat_user_tables") {
        const columns = [{ name: "schemaname", type: "name" }, { name: "relname", type: "name" }, { name: "n_live_tup", type: "bigint" }];
        const rows = SCHEMA.tables.map((item) => [item.schema, item.name, String(item.estimated_rows)]).sort((a, b) => Number(b[2]) - Number(a[2]));
        return { columns, rows, truncated: false, message: null, duration_ms: 3 };
    }
    const found = SCHEMA.tables.find((item) => item.name === name);
    if (!found) return { columns: [{ name: "result", type: "integer" }], rows: [["1"]], truncated: false, message: null, duration_ms: 1 };
    return { columns: found.columns.map(({ name: column, type }) => ({ name: column, type })), rows: sampleRows(found, 0), truncated: false, message: null, duration_ms: 4 };
}

function credentials(password) {
    const url = `postgresql://app:${password}@orders.g1.db.csfx.internal`;
    return { username: "app", database: "app", password, url: `${url}:5432/app?sslmode=require`, read_only_url: `${url}:5433/app?sslmode=require`, ca_certificate: "certificate" };
}

const OPERATIONS = {
    "GET ": (database) => database,
    "GET /status": status,
    "GET /schema": () => SCHEMA,
    "GET /insights": () => INSIGHTS,
    "GET /rows": (_database, _body, search) => rows(search),
    "POST /query": (_database, body) => runSql(body),
    "GET /credentials": () => credentials("initial"),
    "POST /credentials/rotate": () => credentials("rotated"),
    "PATCH ": (database, body) => Object.assign(database, body),
    "DELETE ": (database) => Object.assign(database, { status: "deleting" }),
    "POST /switchover": (_database, body) => ({ message: (leader = body.candidate) }),
    "POST /backups": () => {
        manualBackups.unshift({ label: `manual-${manualBackups.length}`, type: "diff", started_at: ago(0), finished_at: ago(0), database_bytes: 96_000_000, stored_bytes: 900_000, failed: false });
        return {};
    },
};

export function databaseRoute(method, path, send) {
    const match = path.match(/^\/api\/resource-groups\/([^/]+)\/databases(?:\/([^/]+)(\/.+)?)?$/);
    if (!match) return null;
    const [, groupId, id, operation = ""] = match;
    if (!id && method === "GET") return (_body, response) => send(response, 200, groupId === "g1" ? DATABASES : []);
    if (!id && method === "POST") {
        return (body, response) => {
            const created = newDatabase(groupId, body);
            DATABASES.push(created);
            send(response, 201, created);
        };
    }
    if (id === "versions") return (_body, response) => send(response, 200, ["17", "18"]);
    const database = DATABASES.find((item) => item.id === id);
    const run = OPERATIONS[`${method} ${operation}`];
    return database && run ? (body, response, search) => send(response, 200, run(database, body, search)) : null;
}
