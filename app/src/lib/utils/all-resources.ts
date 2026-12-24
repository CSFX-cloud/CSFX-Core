import { ATTENTION_OPTION } from "$lib/components/design-system/filter-select.svelte";
import type { SummaryItem } from "$lib/components/design-system/summary-strip.svelte";
import type { OverviewRow } from "$lib/utils/global-resources";
import { pluralize } from "$lib/utils/format";
import { attentionItem } from "$lib/utils/inventory-summary";
import { isAttentionTone, statusTone } from "$lib/utils/tone";

export interface RowFilters {
    query: string;
    kind: string;
    status: string;
    groupId: string;
}

const WORKLOAD_SERVICES = new Set(["virtual-machines", "docker-containers"]);
const COMPUTE_SERVICES = new Set([...WORKLOAD_SERVICES, "web-apps", "functions"]);

export const isWorkloadRow = (row: OverviewRow) => WORKLOAD_SERVICES.has(row.service);

export const rowKey = (row: OverviewRow) => `${row.kind}:${row.id}`;

export const rowNeedsAttention = (row: OverviewRow) => row.status !== null && isAttentionTone(statusTone(row.status));

const matchesStatus = (row: OverviewRow, status: string) => (status === ATTENTION_OPTION.value ? rowNeedsAttention(row) : row.status === status);

export function filterRows(rows: OverviewRow[], filters: RowFilters): OverviewRow[] {
    const needle = filters.query.trim().toLowerCase();
    return rows.filter(
        (row) =>
            row.name.toLowerCase().includes(needle) &&
            (filters.kind === "" || row.kind === filters.kind) &&
            (filters.status === "" || matchesStatus(row, filters.status)) &&
            (filters.groupId === "" || row.groupId === filters.groupId),
    );
}

const countWhere = (rows: OverviewRow[], match: (row: OverviewRow) => boolean) => rows.filter(match).length;
const ofService = (rows: OverviewRow[], service: string) => countWhere(rows, (row) => row.service === service);

export function summarizeRows(rows: OverviewRow[]): SummaryItem[] {
    const groups = new Set(rows.flatMap((row) => (row.groupId ? [row.groupId] : []))).size;
    const compute = rows.filter((row) => COMPUTE_SERVICES.has(row.service));
    const running = countWhere(compute, (row) => row.status !== null && statusTone(row.status) === "success");
    const volumes = ofService(rows, "block-storage");
    const buckets = ofService(rows, "object-storage");
    const gateways = ofService(rows, "api-gateway");
    const records = ofService(rows, "dns");
    return [
        { label: "Resources", value: rows.length, detail: `· ${pluralize(groups, "group")}` },
        attentionItem(rows.flatMap((row) => (row.status ? [row.status] : []))),
        { label: "Compute", value: compute.length, detail: `· ${running} running` },
        { label: "Storage", value: volumes + buckets, detail: `· ${pluralize(volumes, "volume")}, ${pluralize(buckets, "bucket")}` },
        { label: "Networking", value: gateways + records, detail: `· ${pluralize(gateways, "gateway")}, ${records} DNS` },
    ];
}

export function summarizeScope(rows: OverviewRow[]): SummaryItem[] {
    const groups = new Set(rows.flatMap((row) => (row.groupId ? [row.groupId] : []))).size;
    return [
        { label: "Total", value: rows.length, detail: `· ${pluralize(groups, "group")}` },
        attentionItem(rows.flatMap((row) => (row.status ? [row.status] : []))),
    ];
}
