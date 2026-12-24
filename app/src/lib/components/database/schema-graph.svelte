<script lang="ts">
    import { untrack } from "svelte";
    import { Background, Controls, MarkerType, SvelteFlow, type Edge, type Node } from "@xyflow/svelte";
    import "@xyflow/svelte/dist/style.css";
    import { Table2 } from "@lucide/svelte";
    import type { DatabaseSchema } from "$lib/api/databases";
    import EmptyState from "$lib/components/design-system/empty-state.svelte";
    import TableNode from "$lib/components/database/table-node.svelte";
    import { schemaGraph } from "$lib/utils/schema-layout";
    import { theme } from "$lib/utils/theme.svelte";

    const NODE_TYPES = { table: TableNode };

    let { schema, onselect }: { schema: DatabaseSchema; onselect: (tableId: number) => void } = $props();

    const initial = untrack(() => schemaGraph(schema));
    let nodes = $state.raw<Node[]>(initial.nodes);
    let edges = $state.raw<Edge[]>(initial.edges);
</script>

{#if schema.tables.length === 0}
    <EmptyState icon={Table2} title="No tables yet." description="Connect to the database and create a table to see how they depend on each other." />
{:else}
    <p class="cx-hint">{schema.relations.length} foreign keys. Arrows run from the referenced table to the table that depends on it. Select a table to open it.</p>
    <section class="tp-canvas dbs-graph" aria-label="Table dependencies">
        <SvelteFlow
            bind:nodes
            bind:edges
            nodeTypes={NODE_TYPES}
            colorMode={theme.resolved}
            fitView
            nodesConnectable={false}
            deleteKey={null}
            minZoom={0.1}
            proOptions={{ hideAttribution: true }}
            defaultEdgeOptions={{ markerEnd: { type: MarkerType.ArrowClosed } }}
            onnodeclick={({ node }) => onselect(Number(node.id))}
        >
            <Background gap={22} size={1.3} />
            <Controls showLock={false} />
        </SvelteFlow>
    </section>
{/if}
