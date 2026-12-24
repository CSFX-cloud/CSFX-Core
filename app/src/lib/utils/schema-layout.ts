import type { Edge, Node } from '@xyflow/svelte';
import type { DatabaseSchema, DatabaseTable } from '$lib/api/databases';

const TABLE_WIDTH = 260;
const COLUMN_GAP = 110;
const ROW_GAP = 32;
const HEADER_HEIGHT = 38;
const COLUMN_HEIGHT = 24;
const MAX_TABLES_PER_LANE = 8;
export const MAX_GRAPH_COLUMNS = 12;

export function tableHeight(table: DatabaseTable): number {
    const shown = Math.min(table.columns.length, MAX_GRAPH_COLUMNS);
    const more = table.columns.length > MAX_GRAPH_COLUMNS ? 1 : 0;
    return HEADER_HEIGHT + (shown + more) * COLUMN_HEIGHT;
}

export function dependencyDepths(schema: DatabaseSchema): Map<number, number> {
    const targets = new Map<number, number[]>();
    for (const relation of schema.relations) targets.set(relation.source, [...(targets.get(relation.source) ?? []), relation.target]);
    const depths = new Map<number, number>();
    const visiting = new Set<number>();
    const depthOf = (id: number): number => {
        const known = depths.get(id);
        if (known !== undefined) return known;
        if (visiting.has(id)) return 0;
        visiting.add(id);
        const depth = Math.max(-1, ...(targets.get(id) ?? []).filter((target) => target !== id).map(depthOf)) + 1;
        visiting.delete(id);
        depths.set(id, depth);
        return depth;
    };
    schema.tables.forEach((table) => depthOf(table.id));
    return depths;
}

function lanes(schema: DatabaseSchema): DatabaseTable[][] {
    const depths = dependencyDepths(schema);
    const byDepth: DatabaseTable[][] = [];
    for (const table of schema.tables) (byDepth[depths.get(table.id) ?? 0] ??= []).push(table);
    return byDepth
        .filter(Boolean)
        .flatMap((tables) => Array.from({ length: Math.ceil(tables.length / MAX_TABLES_PER_LANE) }, (_, index) => tables.slice(index * MAX_TABLES_PER_LANE, (index + 1) * MAX_TABLES_PER_LANE)));
}

export function schemaGraph(schema: DatabaseSchema): { nodes: Node[]; edges: Edge[] } {
    const nodes = lanes(schema).flatMap((tables, lane) => {
        let y = 0;
        return tables.map((table): Node => {
            const position = { x: lane * (TABLE_WIDTH + COLUMN_GAP), y };
            y += tableHeight(table) + ROW_GAP;
            const foreignKeys = schema.relations.filter((relation) => relation.source === table.id).flatMap((relation) => relation.source_columns);
            return { id: String(table.id), type: 'table', position, data: { table, foreignKeys } };
        });
    });
    const known = new Set(schema.tables.map((table) => table.id));
    const edges = schema.relations
        .filter((relation) => known.has(relation.target))
        .map((relation): Edge => ({
            id: String(relation.id),
            source: String(relation.target),
            target: String(relation.source),
            label: relation.source_columns.join(', '),
            type: 'smoothstep',
        }));
    return { nodes, edges };
}
