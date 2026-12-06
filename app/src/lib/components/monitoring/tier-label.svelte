<script lang="ts">
    import { ChevronDown, ChevronRight } from "@lucide/svelte";
    import type { NodeProps } from "@xyflow/svelte";
    import { collapsed, toggleCollapsed } from "./topology-collapse.svelte";

    let { data }: NodeProps = $props();

    const role = $derived(String(data.role));
    const isCollapsed = $derived(collapsed.roles.has(role));
</script>

<div class="tp-tier">
    <div class="tp-tier__head">
        <b>{data.label}</b>
        {#if role !== "unassigned"}
            <button
                class="cx-icon-btn cx-icon-btn--sm nodrag nopan"
                type="button"
                aria-expanded={!isCollapsed}
                aria-label={isCollapsed ? `Expand ${data.label}` : `Collapse ${data.label}`}
                title={isCollapsed ? "Show workloads" : "Hide workloads"}
                onclick={() => toggleCollapsed(collapsed.roles, role)}
            >
                {#if isCollapsed}<ChevronRight class="cx-i" aria-hidden="true" />{:else}<ChevronDown class="cx-i" aria-hidden="true" />{/if}
            </button>
        {/if}
    </div>
    <span>{data.description}</span>
</div>
