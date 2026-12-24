import { constants, generateKeyPairSync, privateDecrypt } from "node:crypto";
import { createServer } from "node:http";
import { databaseRoute } from "./mock-databases.mjs";

const PORT = Number(process.env.MOCK_API_PORT ?? 8000);
const SETUP_CODE = "TEST1234";
const TOTP_CODE = "123456";
const TOTP_USERNAME = "totp";
const FINGERPRINT = Array.from({ length: 32 }, (_, index) =>
    ((index * 37 + 11) % 256).toString(16).padStart(2, "0").toUpperCase(),
).join(":");

const { publicKey, privateKey } = generateKeyPairSync("rsa", {
    modulusLength: 2048,
    publicKeyEncoding: { type: "pkcs1", format: "pem" },
    privateKeyEncoding: { type: "pkcs8", format: "pem" },
});

const GIB = 1024 ** 3;
const NODES = [
    { id: "n1", name: "fra-node-01", ip_address: "192.168.1.53", status: "online", role: "master", cpu: 4, memory: 14 },
    { id: "n2", name: "fra-node-02", ip_address: "192.168.1.54", status: "offline", role: "worker", cpu: null, memory: null },
];

let setupCompleted = process.env.MOCK_STATE === "ready";

function jitter(base) {
    return Math.max(1, base + (Math.random() - 0.5) * 6);
}

function trendBucket(count) {
    const error = Math.round(count * 0.1);
    const warn = Math.round(count * 0.2);
    const debug = Math.round(count * 0.1);
    return { count, levels: { ERROR: error, WARN: warn, DEBUG: debug, INFO: count - error - warn - debug } };
}

function agent(node) {
    return {
        id: node.id,
        name: node.name,
        hostname: node.name,
        ip_address: node.ip_address,
        os_type: "linux",
        os_version: "nixos",
        architecture: "x86_64",
        agent_version: "mock",
        status: node.status,
        last_heartbeat: null,
        registered_at: new Date().toISOString(),
        cordoned: false,
        maintenance_until: null,
        role: node.role,
    };
}

function nodeMetrics(node) {
    const online = node.status === "online";
    return {
        agent_id: node.id,
        hostname: node.name,
        status: node.status,
        cpu_usage_percent: online ? jitter(node.cpu) : null,
        memory_total_bytes: online ? 16 * GIB : null,
        memory_used_bytes: online ? (16 * GIB * node.memory) / 100 : null,
        disk_total_bytes: online ? 500 * GIB : null,
        disk_used_bytes: online ? 45 * GIB : null,
    };
}

function clusterStats() {
    return {
        node_count: NODES.length,
        online_count: NODES.filter((node) => node.status === "online").length,
        total_cpu_cores: 8,
        avg_cpu_usage_percent: jitter(4),
        total_memory_bytes: 16 * GIB,
        used_memory_bytes: 1.1 * GIB,
        total_disk_bytes: 500 * GIB,
        used_disk_bytes: 45 * GIB,
        nodes: NODES.map(nodeMetrics),
    };
}

function healthHistory() {
    const hour = 3_600_000;
    const start = Math.floor(Date.now() / hour) * hour - 24 * hour;
    return Array.from({ length: 25 }, (_, index) => ({
        bucket: new Date(start + index * hour).toISOString().replace("Z", ""),
        online_count: 1,
    }));
}

const AGENT_ROUTE = /^\/api\/agents\/([^/]+)(\/metrics\/latest|\/disks)?$/;

function latestMetrics(node) {
    const metrics = nodeMetrics(node);
    return {
        id: `m-${node.id}`,
        agent_id: node.id,
        timestamp: new Date().toISOString(),
        cpu_model: "Mock CPU",
        cpu_cores: 8,
        cpu_threads: 16,
        cpu_usage_percent: metrics.cpu_usage_percent ?? 0,
        memory_total_bytes: metrics.memory_total_bytes ?? 0,
        memory_used_bytes: metrics.memory_used_bytes ?? 0,
        memory_usage_percent: node.memory ?? 0,
        disk_total_bytes: metrics.disk_total_bytes ?? 0,
        disk_used_bytes: metrics.disk_used_bytes ?? 0,
        disk_usage_percent: 9,
        network_rx_bytes: 1.6 * GIB,
        network_tx_bytes: 1.5 * GIB,
        os_name: "NixOS",
        os_version: "25.11",
        kernel_version: "6.12.1",
        hostname: node.name,
        uptime_seconds: 240_000,
    };
}

const DISKS = [
    { device: "/dev/sda", model: "QEMU HARDDISK", media_type: "ssd", total_bytes: 120 * GIB, used_bytes: 6.9 * GIB, mount_point: "/", smart: null },
    { device: "/dev/sr0", model: "QEMU DVD-ROM", media_type: "optical", total_bytes: 1.8 * GIB, used_bytes: 0, mount_point: null, smart: null },
];

function agentRoute(method, path) {
    const match = method === "GET" ? AGENT_ROUTE.exec(path) : null;
    const node = match && NODES.find((entry) => entry.id === match[1]);
    if (!node) return null;
    const handlers = {
        undefined: (_body, response) => send(response, 200, agent(node)),
        "/metrics/latest": (_body, response) => send(response, 200, latestMetrics(node)),
        "/disks": (_body, response) => send(response, 200, DISKS),
    };
    return handlers[match[2]];
}

const GROUP_ID = "g1";
const GROUP = {
    id: GROUP_ID,
    organization_id: "o1",
    name: "test",
    description: null,
    internal_cidr: "10.101.0.0/24",
    status: "active",
    icon: "mdi:cube-outline",
    color: "#818cf8",
    pinned: false,
    has_icon_image: false,
    preview_url: null,
    created_at: "2026-10-20T10:00:00",
    updated_at: null,
};

const WORKLOADS = [
    {
        id: "w1", name: "vm-postgres-01", image: "ubuntu-24.04.iso", cpu_millicores: 2000, memory_bytes: 4 * GIB, disk_bytes: 0,
        status: "running", assigned_agent_id: "n1", container_id: null, env_vars: null, ports: null, volume_mounts: null,
        resource_group_id: GROUP_ID, stack_id: null, service_name: null, restart_policy: "always", max_restarts: null,
        restart_count: 0, runtime_class: "vm", desired_state: "running", cpu_usage_percent: 3, memory_usage_bytes: GIB,
        network_rx_bytes: 0, network_tx_bytes: 0, stats_updated_at: null, created_at: "2026-10-21T10:00:00", updated_at: null,
    },
    {
        id: "w2", name: "web-frontend", image: "nginx:1.27", cpu_millicores: 500, memory_bytes: GIB, disk_bytes: 0,
        status: "running", assigned_agent_id: "n1", container_id: "c1", env_vars: null, ports: [{ container_port: 80, protocol: "tcp", rg_port: null, node_port: null }],
        volume_mounts: null, resource_group_id: GROUP_ID, stack_id: null, service_name: null, restart_policy: "always", max_restarts: null,
        restart_count: 0, runtime_class: "firecracker", desired_state: "running", cpu_usage_percent: 1, memory_usage_bytes: 100_000_000,
        network_rx_bytes: 0, network_tx_bytes: 0, stats_updated_at: null, created_at: "2026-10-21T10:05:00", updated_at: null,
    },
];

const VOLUMES = [
    { id: "v1", name: "pg-data", size_gb: 50, pool: "rbd", status: "attached", attached_to_workload: "w1", resource_group_id: GROUP_ID, created_at: "2026-10-21T10:00:00" },
];

const BUCKETS = [
    { id: "b1", name: "backups", global_alias: "test-backups", exposure: "internal", quota_max_size: null, quota_max_objects: null, status: "active", resource_group_id: GROUP_ID, created_at: "2026-10-22T09:00:00", updated_at: null },
];

const TOPOLOGY = {
    nodes: [
        { id: "cluster", kind: "cluster", label: "Cluster", data: {} },
        ...NODES.map((node) => ({
            id: node.id,
            kind: "agent",
            label: node.name,
            data: { id: node.id, status: node.status, role: node.role, ip_address: node.ip_address, hostname: node.name, os_type: "linux", cpu_percent: node.cpu, memory_percent: node.memory, disk_percent: 9, cordoned: false },
        })),
        { id: GROUP_ID, kind: "resource_group", label: "test", data: { id: GROUP_ID, color: "#818cf8" } },
        { id: "w2", kind: "workload", label: "web-frontend", data: { id: "w2", status: "running", image: "nginx:1.27", runtime_class: "firecracker", resource_group_id: GROUP_ID } },
    ],
    edges: [
        { id: "e-n1", source: "cluster", target: "n1", kind: "member" },
        { id: "e-n2", source: "cluster", target: "n2", kind: "member" },
        { id: "e-w2", source: "n1", target: "w2", kind: "runs" },
    ],
};

const GROUP_ROUTE = /^\/api\/resource-groups\/([^/]+)(\/workloads|\/volumes|\/buckets|\/gateways)?$/;

function groupRoute(method, path) {
    if (method === "PATCH" && path === `/api/resource-groups/${GROUP_ID}`) {
        return (body, response) => send(response, 200, Object.assign(GROUP, body));
    }
    const match = method === "GET" ? GROUP_ROUTE.exec(path) : null;
    if (!match || match[1] === "suggest-cidr") return null;
    const handlers = {
        undefined: GROUP,
        "/workloads": WORKLOADS,
        "/volumes": VOLUMES,
        "/buckets": BUCKETS,
        "/gateways": [],
    };
    return (_body, response) => send(response, 200, handlers[match[2]]);
}

const LOG_PATTERN = [
    ["ERROR", "system", "agent", "n1", "/dev/ttyS0: not a tty"],
    ["WARN", "system", "agent", "n1", "serial-getty@ttyS0.service: scheduled restart"],
    ["INFO", "storage", "object-storage", null, "applied cluster layout v12"],
];

const LOGS = Array.from({ length: 21 }, (_, index) => {
    const [level, classification, service, agentId, message] = LOG_PATTERN[index % 3];
    const at = new Date(Date.now() - index * 10_000).toISOString();
    return {
        id: `l${index}`, service, level, classification, message, agent_id: agentId, workload_id: null, organization_id: null,
        created_at: at, kind: "system", actor_user_id: null, action: null, target_type: null, target_id: null, fields: {},
        occurrences: index % 4 === 0 ? 3 : 1, last_seen_at: at, cef: `CEF:0|csfx|${service}|1|${index}|${message}|5`,
    };
});

const LOG_FACETS = {
    kinds: [{ value: "system", count: 19756 }, { value: "user", count: 2 }],
    classifications: [{ value: "system", count: 16887 }, { value: "storage", count: 2869 }],
    services: [{ value: "agent", count: 16863 }, { value: "object-storage", count: 2869 }, { value: "api-gateway", count: 24 }],
    target_types: [],
    actions: [],
};

const ROLES = [
    { id: "r1", name: "Admin", description: "Full access", is_system_role: true, permission_ids: ["p1", "p2"], restrict_resource_groups: false, resource_group_ids: [] },
    { id: "r2", name: "Viewer", description: null, is_system_role: true, permission_ids: ["p1"], restrict_resource_groups: false, resource_group_ids: [] },
];

const USERS = [
    { id: "u1", username: "admin", email: "admin@local.com", role_id: "r1", role_name: "Admin", force_password_change: false, two_factor_enabled: false, gravatar_email: null, auth_source: "local", joined_at: "2026-10-18T10:00:00" },
];

const PROVIDERS = [
    { id: "i1", slug: "github", display_name: "GitHub", issuer_url: "https://token.actions.example.com", client_id: "abc", redirect_uri: "http://localhost/api/auth/oidc/github/callback", scopes: "openid profile email", username_claim: "preferred_username", email_claim: "email", groups_claim: "groups", default_role_id: "r2", auto_provision: true, enabled: true, user_count: 0 },
];

const BUCKET_ROUTE = /^\/api\/buckets\/([^/]+)(\/objects)?$/;

function bucketRoute(method, path) {
    const match = method === "GET" ? BUCKET_ROUTE.exec(path) : null;
    const bucket = match && BUCKETS.find((entry) => entry.id === match[1]);
    if (!bucket) return null;
    const objects = { objects: [{ key: "dump-2026-10-22.sql.gz", size: 2_100_000_000, last_modified: "2026-10-22T09:00:00" }], folders: ["archive/"], next_continuation_token: null };
    return (_body, response) => send(response, 200, match[2] ? objects : bucket);
}

const USAGE_RANGES = { "1h": [60, 60_000], "24h": [96, 900_000], "7d": [168, 3_600_000] };

function usageHistory(range) {
    const [count, step] = USAGE_RANGES[range] ?? USAGE_RANGES["1h"];
    const end = Math.floor(Date.now() / step) * step;
    return Array.from({ length: count }, (_, index) => ({
        bucket: new Date(end - (count - 1 - index) * step).toISOString().replace("Z", ""),
        cpu: jitter(5 + Math.sin(index / 6) * 3),
        memory: jitter(14 + Math.sin(index / 9) * 2),
        disk: 9,
    }));
}

const EVENTS = [
    { id: "e1", agent_id: "n2", event_type: "node_offline", affected_workloads: null, duration_ms: null, created_at: new Date(Date.now() - 14 * 60_000).toISOString(), severity: "critical", status: "open", resolved_at: null, message: "fra-node-02 stopped responding to heartbeats" },
    { id: "e2", agent_id: "n1", event_type: "cluster_initialized", affected_workloads: null, duration_ms: null, created_at: new Date(Date.now() - 6 * 86_400_000).toISOString(), severity: "info", status: "resolved", resolved_at: null, message: "fra-node-01 set up as the first node" },
];

function decrypt(encoded) {
    return privateDecrypt(
        { key: privateKey, padding: constants.RSA_PKCS1_OAEP_PADDING, oaepHash: "sha256" },
        Buffer.from(encoded, "base64"),
    ).toString("utf8");
}

function session(username) {
    return {
        token: "mock-token",
        user_id: "00000000-0000-0000-0000-000000000001",
        username,
        two_factor_enabled: username === TOTP_USERNAME,
        force_password_change: false,
    };
}

function readBody(request) {
    return new Promise((resolve) => {
        const chunks = [];
        request.on("data", (chunk) => chunks.push(chunk));
        request.on("end", () => resolve(chunks.length ? JSON.parse(Buffer.concat(chunks)) : {}));
    });
}

const SESSION_COOKIE = "auth_token=mock-token";
const SET_SESSION_COOKIE = `${SESSION_COOKIE}; Path=/; HttpOnly; SameSite=Lax`;
const CLEAR_SESSION_COOKIE = "auth_token=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0";

function send(response, status, body, headers = {}) {
    response.writeHead(status, { "Content-Type": "application/json", ...headers });
    response.end(JSON.stringify(body));
}

function hasSession(request) {
    return (request.headers.cookie ?? "").split(";").some((pair) => pair.trim() === SESSION_COOKIE);
}

function handleSetup(body, response) {
    if (setupCompleted) return send(response, 410, { error: "setup already completed" });
    if (body.setup_code !== SETUP_CODE) return send(response, 401, { error: "invalid setup code" });
    setupCompleted = true;
    send(response, 200, { ...session(body.admin_email), recovery_key: "ABCD-EFGH-JKLM-NPQR-STUV-WXYZ" }, { "Set-Cookie": SET_SESSION_COOKIE });
}

function handleLogin(body, response) {
    const password = decrypt(body.encrypted_password);
    const needsCode = body.username === TOTP_USERNAME && body.two_factor_code !== TOTP_CODE;
    if (needsCode && body.two_factor_code === null) return send(response, 403, { error: "two factor required" });
    if (needsCode || password === "wrong") return send(response, 401, { error: "invalid credentials" });
    send(response, 200, session(body.username), { "Set-Cookie": SET_SESSION_COOKIE });
}

const routes = {
    "GET /api/public-key": (_body, response) => send(response, 200, { public_key: publicKey }),
    "GET /api/setup/status": (_body, response) =>
        send(response, 200, {
            state: setupCompleted ? "ready" : "setup_required",
            version: "mock",
            ca_fingerprint: FINGERPRINT,
        }),
    "GET /api/setup/ca.crt": (_body, response) => {
        response.writeHead(200, { "Content-Type": "application/x-pem-file" });
        response.end("-----BEGIN CERTIFICATE-----\nmock\n-----END CERTIFICATE-----\n");
    },
    "POST /api/setup": handleSetup,
    "POST /api/setup/join": (_body, response) => send(response, 200, {}),
    "GET /api/auth/providers": (_body, response) =>
        send(response, 200, [{ slug: "github", display_name: "GitHub" }]),
    "POST /api/login": handleLogin,
    "POST /api/logout": (_body, response) => send(response, 200, {}, { "Set-Cookie": CLEAR_SESSION_COOKIE }),
    "GET /api/validate-session": (_body, response, _query, request) =>
        !hasSession(request) ? send(response, 401, { error: "invalid token" }) : send(response, 200, {
            id: "00000000-0000-0000-0000-000000000001",
            username: "admin",
            email: "admin@local.com",
            gravatar_email: null,
            two_factor_enabled: false,
            force_password_change: false,
        }),
    "GET /api/settings/avatar-fallback": (_body, response) => send(response, 200, { style: "initials" }),
    "GET /api/system/update/status": (_body, response) => send(response, 200, { current_version: "0.2.2" }),
    "GET /api/system/releases": (_body, response) =>
        send(response, 200, { current_version: "0.2.2", update_available: true, latest_stable: "v0.3.0", releases: [] }),
    "GET /api/agents": (_body, response) => send(response, 200, NODES.map(agent)),
    "GET /api/system/stats": (_body, response) => send(response, 200, clusterStats()),
    "GET /api/system/stats/history": (_body, response) => send(response, 200, healthHistory()),
    "GET /api/system/stats/usage": (_body, response, query) => send(response, 200, usageHistory(query.get("range"))),
    "GET /api/logs": (_body, response) => send(response, 200, { entries: LOGS, total: 19756, has_more: true }),
    "GET /api/logs/trend": (_body, response) =>
        send(response, 200, Array.from({ length: 60 }, (_, index) => ({ start: new Date(Date.now() - (60 - index) * 60_000).toISOString(), ...trendBucket(20 + Math.round(Math.abs(Math.sin(index / 4)) * 60)) }))),
    "GET /api/logs/facets": (_body, response) => send(response, 200, LOG_FACETS),
    "GET /api/admin/settings/ssh": (_body, response) => send(response, 200, { enabled: false, expires_at: null, effective: false }),
    "GET /api/ssh/certificates": (_body, response) => send(response, 200, SSH_REQUESTS),
    "GET /api/admin/settings/logs-retention": (_body, response) => send(response, 200, { retention_days: 30 }),
    "GET /api/organization/users": (_body, response) => send(response, 200, USERS),
    "GET /api/organization/roles": (_body, response) => send(response, 200, ROLES.map(({ id, name, description }) => ({ id, name, description }))),
    "GET /api/roles": (_body, response) => send(response, 200, ROLES),
    "GET /api/permissions": (_body, response) => send(response, 200, [{ id: "p1", resource: "agents", action: "view", description: null }, { id: "p2", resource: "agents", action: "manage", description: null }]),
    "GET /api/identity-providers": (_body, response) => send(response, 200, PROVIDERS),
    "GET /api/events": (_body, response) => send(response, 200, EVENTS),
    "GET /api/admin/export-targets": (_body, response) => send(response, 200, EXPORT_TARGETS),
    "GET /api/exports": (_body, response) => send(response, 200, EXPORTS),
    "POST /api/exports": (body, response) => send(response, 202, { id: startExport(body).id }),
    "GET /api/system/resource-counts": (_body, response) => {
        const vms = WORKLOADS.filter((workload) => workload.runtime_class === "vm").length;
        send(response, 200, { resource_groups: 0, vms, containers: WORKLOADS.length - vms, volumes: VOLUMES.length, buckets: BUCKETS.length });
    },
    "GET /api/workloads": (_body, response) => send(response, 200, WORKLOADS),
    "GET /api/volumes": (_body, response) => send(response, 200, VOLUMES),
    "GET /api/buckets": (_body, response) => send(response, 200, BUCKETS),
    "GET /api/resource-groups": (_body, response) => send(response, 200, [GROUP]),
    "GET /api/resource-groups/suggest-cidr": (_body, response) => send(response, 200, { internal_cidr: "10.101.1.0/24" }),
    "GET /api/topology": (_body, response) => send(response, 200, TOPOLOGY),
    "POST /__reset": (_body, response) => {
        setupCompleted = false;
        send(response, 200, { state: "setup_required" });
    },
};

const SSH_REQUESTS = [
    { id: "5b1d2c3e-4f50-4a61-8b72-9c83d4e5f601", agent_id: "a1", node: "node-1", requester_id: "00000000-0000-0000-0000-000000000002", requester: "operator", principal: "node-a1", public_key: "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAMDAwMDAwMDAwMDAwMDAwMDAwMDAwMDAwMDAwMDAwMD", approval_expires_at: new Date(Date.now() + 8 * 60_000).toISOString() },
    { id: "6c2e3d4f-5061-4b72-9c83-ad94e5f60712", agent_id: "a1", node: "node-1", requester_id: "00000000-0000-0000-0000-000000000001", requester: "admin", principal: "node-a1", public_key: "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUF", approval_expires_at: new Date(Date.now() + 9 * 60_000).toISOString() },
];

function sshRoute(method, path) {
    const approve = path.match(/^\/api\/ssh\/certificates\/([^/]+)\/approve$/);
    if (!approve || method !== "POST") return null;
    return (_body, response) => {
        const index = SSH_REQUESTS.findIndex((request) => request.id === approve[1]);
        if (index === -1) return send(response, 404, { error: "certificate request not found" });
        const [approved] = SSH_REQUESTS.splice(index, 1);
        send(response, 200, { ...approved, status: "issued", certificate: null });
    };
}

const EXPORT_TARGETS = [
    { name: "offsite", kind: "s3", location: "https://s3.example.com/backups/csfx/prod", encrypted: true, default: true },
    { name: "local", kind: "local", location: "/var/lib/csfx-cp/exports", encrypted: false, default: false },
];

const EXPORT_MANIFEST = {
    csfx_version: "0.2.2",
    created_at: "2026-11-18T10:00:00Z",
    consistency: "crash",
    encryption: {},
    artifacts: [
        { name: "config/organization.json", kind: "table", source_id: null, bytes: 1204, sha256: "ab" },
        { name: "config/user.json", kind: "table", source_id: null, bytes: 3380, sha256: "cd" },
        { name: "database/postgres.dump", kind: "database", source_id: null, bytes: 438848, sha256: "ef" },
    ],
};

const EXPORTS = [
    { id: "3f7a0c52-1d0e-4b7c-9d20-6a1e2f3b4c5d", scope_kind: "config", scope_id: null, status: "completed", manifest: EXPORT_MANIFEST, error: null, created_by: null, created_at: "2026-11-18T10:00:00Z", finished_at: "2026-11-18T10:00:02Z" },
    { id: "9a8b7c6d-5e4f-4a3b-8c2d-1e0f9a8b7c6d", scope_kind: "volume", scope_id: "v1", status: "failed", manifest: null, error: "upstream service failed: ceph is not configured", created_by: null, created_at: "2026-11-17T21:30:00Z", finished_at: "2026-11-17T21:30:01Z" },
];

const EXPORT_COMPLETION_DELAY_MS = 4000;

function startExport(body) {
    const record = {
        id: crypto.randomUUID(),
        scope_kind: body.scope.kind,
        scope_id: body.scope.id,
        status: "running",
        manifest: null,
        error: null,
        created_by: null,
        created_at: new Date().toISOString(),
        finished_at: null,
    };
    EXPORTS.unshift(record);
    setTimeout(() => {
        record.status = "completed";
        record.manifest = EXPORT_MANIFEST;
        record.finished_at = new Date().toISOString();
    }, EXPORT_COMPLETION_DELAY_MS);
    return record;
}

function backupRoute(method, path) {
    const target = path.match(/^\/api\/admin\/export-targets\/([^/]+)(\/test)?$/);
    if (target && method === "PUT") {
        return (body, response) => {
            const view = { name: decodeURIComponent(target[1]), kind: body.kind, location: body.path ?? `${body.endpoint}/${body.bucket}/${body.prefix}`, encrypted: body.passphrase !== null, default: body.default };
            EXPORT_TARGETS.push(view);
            send(response, 200, view);
        };
    }
    if (target && method === "DELETE") {
        return (_body, response) => {
            EXPORT_TARGETS.splice(0, EXPORT_TARGETS.length, ...EXPORT_TARGETS.filter((item) => item.name !== decodeURIComponent(target[1])));
            response.writeHead(204).end();
        };
    }
    if (target && method === "POST") return (_body, response) => response.writeHead(204).end();
    if (method === "POST" && /^\/api\/exports\/[^/]+\/restore$/.test(path)) return (_body, response) => send(response, 200, {});
    return null;
}

createServer(async (request, response) => {
    const path = request.url.split("?")[0];
    const routeKey = `${request.method} ${path}`;
    const route = (Object.hasOwn(routes, routeKey) ? routes[routeKey] : undefined) ?? agentRoute(request.method, path) ?? groupRoute(request.method, path) ?? databaseRoute(request.method, path, send) ?? bucketRoute(request.method, path) ?? backupRoute(request.method, path) ?? sshRoute(request.method, path);
    if (!route) return send(response, 404, { error: "not found" });
    route(await readBody(request), response, new URL(request.url, "http://localhost").searchParams, request);
}).listen(PORT, () => {
    console.info(`[INFO] mock api listening port=${PORT} setup_code=${SETUP_CODE} totp_user=${TOTP_USERNAME} totp_code=${TOTP_CODE}`);
});
