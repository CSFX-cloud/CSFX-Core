<script lang="ts">
    import { Handle, Position, type NodeProps } from "@xyflow/svelte";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import ServiceIcon from "$lib/components/shell/service-icon.svelte";
    import { formatRate, type Flow } from "$lib/utils/topology-traffic";
    import { topologyBrand, topologyService } from "$lib/utils/topology-service";

    const SMALL_TYPES = ["cluster", "internet", "unassigned"];

    let { data, type, selected }: NodeProps = $props();

    const flow = $derived(data.flow as Flow | undefined);
    const small = $derived(SMALL_TYPES.includes(type ?? ""));
    const subtitle = $derived(type === "workload" ? String(data.image ?? "") : type === "volume" ? `${data.size_gb} GB` : String(data.subtitle ?? ""));
</script>

<Handle type="target" position={Position.Top} />
<Handle type="target" position={Position.Left} id="left" />
<div
    class="tp-card {small ? 'tp-card--small' : ''} {selected ? 'is-selected' : ''}"
    style={data.groupColor ? `border-left: 3px solid ${data.groupColor}` : ""}
>
    <div class="tp-card__row">
        <ServiceIcon name={topologyService(type ?? "", data)} brand={topologyBrand(type ?? "", data)} size="sm" />
        <span class="tp-card__label">{data.label}</span>
        {#if !small}<StatusIndicator status={String(data.status ?? "")} />{/if}
    </div>
    {#if flow}
        <div class="tp-flow"><span class="tp-flow__rx">&darr; {formatRate(flow.rx)}</span><span class="tp-flow__tx">&uarr; {formatRate(flow.tx)}</span></div>
    {:else if subtitle}
        <div class="tp-card__sub">{subtitle}</div>
    {/if}
</div>
<Handle type="source" position={Position.Bottom} />
<Handle type="source" position={Position.Right} id="right" />
