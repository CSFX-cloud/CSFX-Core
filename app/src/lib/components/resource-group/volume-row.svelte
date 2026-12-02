<script lang="ts">
    import { Trash2 } from "@lucide/svelte";
    import type { Volume } from "$lib/api/resource-groups";
    import ActionMenu from "$lib/components/resource-group/action-menu.svelte";
    import type { MenuAction } from "$lib/components/resource-group/menu-action";
    import ServiceIcon from "$lib/components/shell/service-icon.svelte";
    import RowOwner from "$lib/components/resource-group/row-owner.svelte";
    import { formatUtc } from "$lib/utils/format";
    import RowId from "$lib/components/resource-group/row-id.svelte";
    import RowSelect from "$lib/components/resource-group/row-select.svelte";
    import ResourceStatus from "$lib/components/resource-group/resource-status.svelte";
    
    let { v, owner, selected = false, onSelect, onDelete }: { v: Volume; owner?: string; selected?: boolean; onSelect?: () => void; onDelete: () => void } = $props();

    const actions = $derived<MenuAction[]>([{ label: "Delete", icon: Trash2, onselect: onDelete, danger: true, disabled: v.status === "in_use" }]);
</script>

<tr aria-selected={selected}>
    <RowSelect checked={selected} label="Select {v.name}" ontoggle={onSelect} />
    <td>
        <div class="rs-name">
            <ServiceIcon plain name="block-storage" />
            <span class="rs-text"><b>{v.name}</b></span>
        </div>
    </td>
    <td><ResourceStatus status={v.status} /></td>
    <RowId id={v.id} />
    <td class="cx-soft">{v.size_gb} GB &middot; {v.pool}</td>
    <td class="cx-soft">&mdash;</td>
    <RowOwner name={owner} />
    <td class="cx-num">{formatUtc(v.created_at)}</td>
    <td><ActionMenu label="Actions for {v.name}" {actions} /></td>
</tr>
