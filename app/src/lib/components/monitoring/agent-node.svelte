<script lang="ts">
    import { ChevronDown, ChevronRight } from "@lucide/svelte";
    import { Handle, Position, type NodeProps } from "@xyflow/svelte";
    import { statusTone } from "$lib/utils/tone";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import ServiceIcon from "$lib/components/shell/service-icon.svelte";
    import { formatRate, type Flow } from "$lib/utils/topology-traffic";
    import { topologyService } from "$lib/utils/topology-service";
    import { collapsed, toggleCollapsed } from "./topology-collapse.svelte";

    let { data, selected }: NodeProps = $props();

    const status = $derived(String(data.status ?? "unknown"));
    const online = $derived(statusTone(status) === "success");

    const flow = $derived(data.flow as Flow | undefined);
    const childCount = $derived(Number(data.childCount ?? 0));
    const isCollapsed = $derived(Boolean(data.collapsed));

    function toggle(event: MouseEvent) {
        event.stopPropagation();
        toggleCollapsed(collapsed.agents, String(data.id));
    }

    function percent(value: unknown): string {
        return typeof value === "number" ? `${value.toFixed(1)}%` : "—";
    }
</script>

<Handle type="target" position={Position.Top} />
<div class="tp-node {online ? '' : 'tp-node--off'} {selected ? 'is-selected' : ''} {data.cordoned ? 'tp-node--off' : ''}">
    <span class="tp-node__top">
        <ServiceIcon name={topologyService("agent", data)} />
        <b>{data.label}</b>
        <StatusIndicator {status} />
    </span>
    <span class="tp-node__ip">{data.ip_address ?? data.hostname} &middot; {data.detail ?? data.role}</span>
    <span class="tp-node__ip">Agent v{data.agent_version ?? "unknown"}</span>
    {#if flow}
        <span class="tp-flow"><span class="tp-flow__rx">&darr; {formatRate(flow.rx)}</span><span class="tp-flow__tx">&uarr; {formatRate(flow.tx)}</span></span>
    {/if}
    <span class="tp-node__metrics">
        <span>CPU<b>{percent(data.cpu_percent)}</b></span>
        <span>RAM<b>{percent(data.memory_percent)}</b></span>
        <span>Disk<b>{percent(data.disk_percent)}</b></span>
    </span>
    {#if childCount > 0}
        <button class="tp-node__toggle nodrag nopan" type="button" aria-expanded={!isCollapsed} onclick={toggle}>
            {#if isCollapsed}<ChevronRight class="cx-i" aria-hidden="true" />{:else}<ChevronDown class="cx-i" aria-hidden="true" />{/if}
            {childCount} workloads
        </button>
    {/if}
</div>
<Handle type="source" position={Position.Bottom} />
