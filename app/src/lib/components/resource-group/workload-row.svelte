<script lang="ts">
    import { ChevronDown, ChevronUp, RefreshCw, Square, Trash2 } from "@lucide/svelte";
    import type { Workload } from "$lib/api/resource-groups";
    import ActionMenu from "$lib/components/resource-group/action-menu.svelte";
    import type { MenuAction } from "$lib/components/resource-group/menu-action";
    import { workloadDetails } from "$lib/utils/resource-items";
    import ServiceIcon from "$lib/components/shell/service-icon.svelte";
    import OwnerCell from "$lib/components/design-system/owner-cell.svelte";
    import { formatUtc } from "$lib/utils/format";
    import CopyableId from "$lib/components/design-system/copyable-id.svelte";
    import SelectionCell from "$lib/components/design-system/selection-cell.svelte";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import ProgressRing from "$lib/components/design-system/progress-ring.svelte";
    import { knownWorkloadIcon } from "$lib/utils/image-icon";

    type Props = {
        w: Workload;
        href: string;
        icon: string;
        nodeName: string;
        indented?: boolean;
        owner?: string;
        selected?: boolean;
        onSelect?: () => void;
        update?: "new" | "old" | null;
        rollout?: { open: boolean; progress: string; fraction: number; ontoggle: () => void };
        label?: string;
        onRestart: () => void;
        onStop: () => void;
        onDelete: () => void;
    };

    let { w, href, icon, nodeName, indented = false, owner, selected = false, onSelect, update = null, rollout, label, onRestart, onStop, onDelete }: Props = $props();

    const details = $derived(workloadDetails(w));
    const actions = $derived<MenuAction[]>([
        { label: "Restart", icon: RefreshCw, onselect: onRestart, disabled: update !== null },
        { label: "Stop", icon: Square, onselect: onStop, disabled: w.desired_state === "stopped" },
        { label: "Delete", icon: Trash2, onselect: onDelete, danger: true },
    ]);
</script>

<tr aria-selected={selected}>
    <SelectionCell checked={selected} label="Select {w.service_name ?? w.name}" ontoggle={onSelect} />
    <td>
        <div class="rs-name {indented ? 'rs-name--child' : ''}">
            <ServiceIcon plain name={icon} brand={icon === "api-gateway" ? null : knownWorkloadIcon(w.image, w.runtime_class)} />
            <a class="rs-link" {href}>{label ?? w.service_name ?? w.name}</a>
        </div>
    </td>
    <td>
        {#if rollout && !w.rollout_error}
            <button class="rg-roll-btn" type="button" aria-expanded={rollout.open} aria-label="Toggle rollout details" onclick={rollout.ontoggle}>
                <ProgressRing fraction={rollout.fraction} size={14} stroke={1.75} radius={5.25} accent />
                Rolling out
                <small>{rollout.progress}</small>
                {#if rollout.open}<ChevronUp class="cx-i" aria-hidden="true" />{:else}<ChevronDown class="cx-i" aria-hidden="true" />{/if}
            </button>
        {:else}
            <StatusIndicator status={w.status} title={w.status_reason ?? undefined} />
        {/if}
        {#if w.rollout_error}
            <span class="cx-badge cx-badge--danger" title={w.rollout_error}>Update failed</span>
        {/if}
        {#if update === "new" && w.rollout_error}
            <span class="cx-badge cx-badge--warning" title="This is the updated instance. Traffic switches to it once it has run stably, then the old instance is removed.">New version</span>
        {:else if update === "old"}
            <span class="cx-badge" title="This instance keeps serving until the new version is ready, then it is removed.">Old version</span>
        {/if}
        {#if w.restart_count > 0}
            <span class="rs-restarts" title="Restarted {w.restart_count} time{w.restart_count === 1 ? '' : 's'}{w.max_restarts !== null ? ` (max ${w.max_restarts})` : ''}">
                &#8635; {w.restart_count}
            </span>
        {/if}
    </td>
    <td><CopyableId id={w.id} short /></td>
    <td class="cx-soft">
        {details}
        {#if w.status_reason}<span class="cx-hint cx-hint--error rs-reason">{w.status_reason}</span>{/if}
    </td>
    <td class="cx-soft">{nodeName}</td>
    <OwnerCell name={owner} />
    <td class="cx-num">{formatUtc(w.created_at)}</td>
    <td><ActionMenu label="Actions for {w.service_name ?? w.name}" {actions} /></td>
</tr>
