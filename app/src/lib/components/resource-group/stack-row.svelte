<script lang="ts">
    import { ChevronDown, ChevronUp, RefreshCw, Square, Trash2 } from "@lucide/svelte";
    import ActionMenu from "$lib/components/resource-group/action-menu.svelte";
    import type { MenuAction } from "$lib/components/resource-group/menu-action";
    import ServiceIcon from "$lib/components/shell/service-icon.svelte";
    import OwnerCell from "$lib/components/design-system/owner-cell.svelte";
    import { formatUtc } from "$lib/utils/format";
    import CopyableId from "$lib/components/design-system/copyable-id.svelte";
    import SelectionCell from "$lib/components/design-system/selection-cell.svelte";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import { stackStatus, type WorkloadStack } from "$lib/utils/resource-items";

    type Props = {
        stack: WorkloadStack;
        expanded: boolean;
        href: string;
        nodeName: string;
        owner?: string;
        selected?: boolean;
        onSelect?: () => void;
        onToggle: () => void;
        onRestart: () => void;
        onStop: () => void;
        onDelete: () => void;
    };

    let { stack, expanded, href, nodeName, owner, selected = false, onSelect, onToggle, onRestart, onStop, onDelete }: Props = $props();

    const current = $derived(stack.children.filter((child) => !child.replaces_workload_id && !child.retire_after));
    const updating = $derived(stack.children.some((child) => child.replaces_workload_id));
    const failure = $derived(stack.children.find((child) => child.rollout_error)?.rollout_error ?? null);
    const reason = $derived(current.find((child) => child.status_reason)?.status_reason ?? null);
    const status = $derived(stackStatus(current));
    const running = $derived(current.filter((child) => child.status === "running").length);
    const actions = $derived<MenuAction[]>([
        { label: "Restart stack", icon: RefreshCw, onselect: onRestart },
        { label: "Stop stack", icon: Square, onselect: onStop },
        { label: "Delete stack", icon: Trash2, onselect: onDelete, danger: true },
    ]);
</script>

<tr aria-selected={selected}>
    <SelectionCell checked={selected} label="Select {stack.stack_name}" ontoggle={onSelect} />
    <td>
        <div class="rs-name">
            <button class="rs-expand" type="button" aria-label={expanded ? "Collapse stack" : "Expand stack"} aria-expanded={expanded} onclick={onToggle}>
                {#if expanded}<ChevronUp class="cx-i" aria-hidden="true" />{:else}<ChevronDown class="cx-i" aria-hidden="true" />{/if}
            </button>
            <ServiceIcon plain name="docker-compose" />
            <a class="rs-link" {href}>{stack.stack_name}</a>
        </div>
    </td>
    <td>
        <StatusIndicator status={status} title={reason ?? `${running}/${current.length} running`} />
        {#if updating}<span class="cx-badge cx-badge--warning" title="A new version is starting next to the running one.">Updating</span>{/if}
        {#if failure}<span class="cx-badge cx-badge--danger" title={failure}>Update failed</span>{/if}
    </td>
    <td><CopyableId id={stack.stack_id} short /></td>
    <td class="cx-soft">{current.length} services &middot; {running} running</td>
    <td class="cx-soft">{nodeName}</td>
    <OwnerCell name={owner} />
    <td class="cx-num">{stack.children[0] ? formatUtc(stack.children[0].created_at) : "—"}</td>
    <td><ActionMenu label="Actions for {stack.stack_name}" {actions} /></td>
</tr>
