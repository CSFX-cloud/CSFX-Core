<script lang="ts">
    import { Archive, Trash2 } from "@lucide/svelte";
    import type { Volume } from "$lib/api/resource-groups";
    import ActionMenu from "$lib/components/resource-group/action-menu.svelte";
    import type { MenuAction } from "$lib/components/resource-group/menu-action";
    import ServiceIcon from "$lib/components/shell/service-icon.svelte";
    import OwnerCell from "$lib/components/design-system/owner-cell.svelte";
    import { formatUtc } from "$lib/utils/format";
    import CopyableId from "$lib/components/design-system/copyable-id.svelte";
    import SelectionCell from "$lib/components/design-system/selection-cell.svelte";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    
    let { v, owner, selected = false, onSelect, onDelete, onBackup }: { v: Volume; owner?: string; selected?: boolean; onSelect?: () => void; onDelete: () => void; onBackup: () => void } = $props();

    const actions = $derived<MenuAction[]>([{ label: "Back up", icon: Archive, onselect: onBackup }, { label: "Delete", icon: Trash2, onselect: onDelete, danger: true, disabled: v.status === "in_use" }]);
</script>

<tr aria-selected={selected}>
    <SelectionCell checked={selected} label="Select {v.name}" ontoggle={onSelect} />
    <td>
        <div class="rs-name">
            <ServiceIcon plain name="block-storage" />
            <span class="rs-text"><b>{v.name}</b></span>
        </div>
    </td>
    <td><StatusIndicator status={v.status} /></td>
    <td><CopyableId id={v.id} short /></td>
    <td class="cx-soft">{v.size_gb} GB &middot; {v.pool}</td>
    <td class="cx-soft">&mdash;</td>
    <OwnerCell name={owner} />
    <td class="cx-num">{formatUtc(v.created_at)}</td>
    <td><ActionMenu label="Actions for {v.name}" {actions} /></td>
</tr>
