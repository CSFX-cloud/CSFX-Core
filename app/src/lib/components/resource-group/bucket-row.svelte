<script lang="ts">
    import { FolderOpen, Settings, Trash2 } from "@lucide/svelte";
    import { goto } from "$app/navigation";
    import type { Bucket } from "$lib/api/resource-groups";
    import ActionMenu from "$lib/components/resource-group/action-menu.svelte";
    import type { MenuAction } from "$lib/components/resource-group/menu-action";
    import ServiceIcon from "$lib/components/shell/service-icon.svelte";
    import RowOwner from "$lib/components/resource-group/row-owner.svelte";
    import RowId from "$lib/components/resource-group/row-id.svelte";
    import RowSelect from "$lib/components/resource-group/row-select.svelte";
    import ResourceStatus from "$lib/components/resource-group/resource-status.svelte";
    import { formatBytes, formatUtc } from "$lib/utils/format";
    
    let { b, owner, selected = false, onSelect, onDelete }: { b: Bucket; owner?: string; selected?: boolean; onSelect?: () => void; onDelete: () => void } = $props();

    const browse = () => goto(`/buckets/${b.id}`);

    const actions = $derived<MenuAction[]>([
        { label: "Browse", icon: FolderOpen, onselect: browse },
        { label: "Settings", icon: Settings, onselect: () => goto(`/buckets/${b.id}?tab=settings`) },
        { label: "Delete", icon: Trash2, onselect: onDelete, danger: true },
    ]);
</script>

<tr aria-selected={selected}>
    <RowSelect checked={selected} label="Select {b.name}" ontoggle={onSelect} />
    <td>
        <div class="rs-name">
            <ServiceIcon plain name="object-storage" />
            <span class="rs-text">
                <button class="rs-link" type="button" onclick={browse}>{b.name}</button>
                <span>{b.global_alias}</span>
            </span>
        </div>
    </td>
    <td><ResourceStatus status={b.status} /></td>
    <RowId id={b.id} />
    <td class="cx-soft">{b.quota_max_size ? formatBytes(b.quota_max_size) : "unlimited"} &middot; {b.exposure}</td>
    <td class="cx-soft">&mdash;</td>
    <RowOwner name={owner} />
    <td class="cx-num">{formatUtc(b.created_at)}</td>
    <td><ActionMenu label="Actions for {b.name}" {actions} /></td>
</tr>
