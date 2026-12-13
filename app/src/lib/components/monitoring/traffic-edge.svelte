<script lang="ts">
    import { BaseEdge, getSmoothStepPath, Position, type EdgeProps } from "@xyflow/svelte";

    type Vector = { x: number; y: number };
    type Stream = { key: string; className: string; dashes: string };

    const BLOCK = 4;
    const PITCH = 6;
    const PERIOD = 24;
    const LEVELS = [1, 2, 3, 4];
    const HEAT_LIMITS = [20, 60, 120, 240];
    const LANE_LIMITS = [20, 120];
    const STEP_MS = [170, 150, 130, 110, 90];
    const POSITION_VECTORS: Record<Position, Vector> = {
        [Position.Top]: { x: 0, y: -1 },
        [Position.Bottom]: { x: 0, y: 1 },
        [Position.Left]: { x: -1, y: 0 },
        [Position.Right]: { x: 1, y: 0 },
    };

    const bucketOf = (value: number, limits: number[]) => limits.filter((limit) => value >= limit).length;

    let { id, sourceX, sourceY, targetX, targetY, sourcePosition, targetPosition, data, style: baseStyle }: EdgeProps = $props();

    const rx = $derived(Number(data?.rx ?? 0));
    const tx = $derived(Number(data?.tx ?? 0));
    const active = $derived(rx + tx > 0);
    const heat = $derived(bucketOf(rx + tx, HEAT_LIMITS));
    const lanes = $derived(bucketOf(rx + tx, LANE_LIMITS) + 1);
    const rxShare = $derived(Math.round((rx / Math.max(rx + tx, Number.EPSILON)) * 4) / 4);
    const stepPosition = $derived(Number(data?.stepPosition ?? 0.5));
    const center = $derived(getSmoothStepPath({ sourceX, sourceY, targetX, targetY, sourcePosition, targetPosition, stepPosition }));
    const offsets = $derived(Array.from({ length: lanes }, (_, lane) => (lane - (lanes - 1) / 2) * PITCH));
    const streams = $derived(offsets.map((_, lane) => streamsOf(lane, heat, rxShare)));
    const style = $derived(`stroke-width: ${BLOCK}px; --tp-loop: ${PERIOD * PITCH}px; --tp-duration: ${PERIOD * STEP_MS[heat]}ms; --tp-steps: ${PERIOD}`);

    function random(seed: number): () => number {
        let state = seed;
        return () => {
            state = (state + 0x6d2b79f5) | 0;
            let mixed = Math.imul(state ^ (state >>> 15), 1 | state);
            mixed ^= mixed + Math.imul(mixed ^ (mixed >>> 7), 61 | mixed);
            return ((mixed ^ (mixed >>> 14)) >>> 0) / 4294967296;
        };
    }

    const seedOf = (text: string) => [...text].reduce((hash, char) => Math.imul(hash ^ char.charCodeAt(0), 16777619), 2166136261);

    const dashesOf = (cells: boolean[]) => cells.map((on) => (on ? `${BLOCK} ${PITCH - BLOCK}` : `0 ${PITCH}`)).join(" ");

    function streamsOf(lane: number, level: number, share: number): Stream[] {
        const next = random(seedOf(`${id}:${lane}`));
        const occupancy = 0.3 + 0.12 * level;
        const cells = Array.from({ length: PERIOD }, () => ({
            on: next() < occupancy,
            direction: next() < share ? "rx" : "tx",
            level: Math.min(4, 1 + Math.floor(level / 2) + Math.floor(next() * 2)),
        }));
        return ["rx", "tx"].flatMap((direction) =>
            LEVELS.map((brightness) => ({
                key: `${direction}${brightness}`,
                className: `tp-px tp-px--${direction} tp-px--l${brightness}`,
                dashes: dashesOf(cells.map((cell) => cell.on && cell.direction === direction && cell.level === brightness)),
            })).filter((stream) => stream.dashes.includes(`${BLOCK} `)),
        );
    }

    const sideOf = (vector: Vector): Vector => ({ x: -vector.y, y: vector.x });

    function lanePath(offset: number): string {
        const exit = POSITION_VECTORS[sourcePosition];
        const entry = POSITION_VECTORS[targetPosition];
        const from = sideOf(exit);
        const to = sideOf({ x: -entry.x, y: -entry.y });
        const bus = exit.y !== 0 && entry.y !== 0 ? { centerY: sourceY + (targetY - sourceY) * stepPosition + offset * Math.sign(targetX - sourceX || 1) } : {};
        return getSmoothStepPath({
            sourceX: sourceX + offset * from.x,
            sourceY: sourceY + offset * from.y,
            targetX: targetX + offset * to.x,
            targetY: targetY + offset * to.y,
            sourcePosition,
            targetPosition,
            borderRadius: 0,
            ...bus,
        })[0];
    }
</script>

<BaseEdge {id} path={center[0]} labelX={center[1]} labelY={center[2]} style={active ? "stroke: transparent" : baseStyle} />
{#if active}
    <g {style}>
        {#each offsets as offset, lane (lane)}
            {@const path = lanePath(offset)}
            <path class="tp-px tp-px--track" d={path} style="stroke-dasharray: {BLOCK} {PITCH - BLOCK}" />
            {#each streams[lane] as stream (stream.key)}
                <path class={stream.className} d={path} style="stroke-dasharray: {stream.dashes}" />
            {/each}
        {/each}
    </g>
{/if}
