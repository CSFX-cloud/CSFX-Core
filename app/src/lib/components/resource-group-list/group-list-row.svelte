<script lang="ts">
    import { Check, ExternalLink, Plus, Settings, Trash2 } from "@lucide/svelte";
    import { goto } from "$app/navigation";
    import CopyableId from "$lib/components/design-system/copyable-id.svelte";
    import OwnerCell from "$lib/components/design-system/owner-cell.svelte";
    import SelectionCell from "$lib/components/design-system/selection-cell.svelte";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import ActionMenu from "$lib/components/resource-group/action-menu.svelte";
    import type { MenuAction } from "$lib/components/resource-group/menu-action";
    import RgIcon from "$lib/components/rg-icon.svelte";
    import { formatUtc, pluralize } from "$lib/utils/format";
    import type { GroupListRow } from "$lib/utils/group-list";

    const ICON_SIZE = 18;

    type Props = {
        row: GroupListRow;
        owner?: string;
        selected: boolean;
        onSelect: () => void;
        onTogglePin: () => void;
        onDelete: () => void;
    };

    let { row, owner, selected, onSelect, onTogglePin, onDelete }: Props = $props();

    const group = $derived(row.group);
    const href = $derived(`/resource-groups/${group.id}`);
    const actions = $derived<MenuAction[]>([
        { label: "Open", icon: ExternalLink, onselect: () => goto(href) },
        { label: "Settings", icon: Settings, onselect: () => goto(`${href}/settings`) },
        { label: group.pinned ? "Remove from favorites" : "Add to favorites", icon: group.pinned ? Check : Plus, onselect: onTogglePin },
        { label: "Delete", icon: Trash2, onselect: onDelete, danger: true, disabled: group.status === "deleting" },
    ]);
</script>

<tr aria-selected={selected}>
    <SelectionCell checked={selected} label="Select {group.name}" ontoggle={onSelect} />
    <td>
        <div class="rs-name">
            <RgIcon id={group.id} icon={group.icon} color={group.color} hasIconImage={group.has_icon_image} size={ICON_SIZE} />
            <span class="rs-text">
                <a class="rs-link" {href}>{group.name}</a>
                {#if group.description}<span>{group.description}</span>{/if}
            </span>
        </div>
    </td>
    <td><StatusIndicator tone={row.health.tone} label={row.health.label} /></td>
    <td><CopyableId id={group.id} short /></td>
    <td class="cx-soft">
        {pluralize(row.inventory.workloads.length, "workload")} · {pluralize(row.inventory.volumes.length, "volume")} · {pluralize(row.inventory.buckets.length, "bucket")}
    </td>
    <td class="cx-num">{group.internal_cidr}</td>
    <OwnerCell name={owner} />
    <td class="cx-num">{formatUtc(group.created_at)}</td>
    <td><ActionMenu label="Actions for {group.name}" {actions} /></td>
</tr>
