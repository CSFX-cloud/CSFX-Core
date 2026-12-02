<script lang="ts">
    import { ChevronDown, ChevronUp, RefreshCw, Square, Trash2 } from "@lucide/svelte";
    import type { Workload } from "$lib/api/resource-groups";
    import ActionMenu from "$lib/components/resource-group/action-menu.svelte";
    import type { MenuAction } from "$lib/components/resource-group/menu-action";
    import { workloadDetails } from "$lib/utils/resource-items";
    import ServiceIcon from "$lib/components/shell/service-icon.svelte";
    import RowOwner from "$lib/components/resource-group/row-owner.svelte";
    import { formatUtc } from "$lib/utils/format";
    import RowId from "$lib/components/resource-group/row-id.svelte";
    import RowSelect from "$lib/components/resource-group/row-select.svelte";
    import ResourceStatus from "$lib/components/resource-group/resource-status.svelte";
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
    <RowSelect checked={selected} label="Select {w.service_name ?? w.name}" ontoggle={onSelect} />
    <td>
        <div class="rs-name {indented ? 'rs-name--child' : ''}">
            <ServiceIcon plain name={icon} brand={icon === "api-gateway" ? null : knownWorkloadIcon(w.image, w.runtime_class)} />
            <a class="rs-link" {href}>{label ?? w.service_name ?? w.name}</a>
        </div>
    </td>
    <td>
        {#if rollout && !w.rollout_error}
            <button class="rg-roll-btn" type="button" aria-expanded={rollout.open} aria-label="Toggle rollout details" onclick={rollout.ontoggle}>
                <svg class="rg-ring" viewBox="0 0 16 16" aria-hidden="true"><circle cx="8" cy="8" r="6" /><circle class="rg-ring__fill" cx="8" cy="8" r="6" pathLength="100" stroke-dasharray="{rollout.fraction * 100} 100" /></svg>
                Rolling out
                <small>{rollout.progress}</small>
                {#if rollout.open}<ChevronUp class="cx-i" aria-hidden="true" />{:else}<ChevronDown class="cx-i" aria-hidden="true" />{/if}
            </button>
        {:else}
            <ResourceStatus status={w.status} />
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
    <RowId id={w.id} />
    <td class="cx-soft">{details}</td>
    <td class="cx-soft">{nodeName}</td>
    <RowOwner name={owner} />
    <td class="cx-num">{formatUtc(w.created_at)}</td>
    <td><ActionMenu label="Actions for {w.service_name ?? w.name}" {actions} /></td>
</tr>
