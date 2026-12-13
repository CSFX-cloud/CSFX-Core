<script lang="ts">
    import { ExternalLink, RefreshCw, Square } from "@lucide/svelte";
    import { goto } from "$app/navigation";
    import type { ResourceGroup } from "$lib/api/resource-groups";
    import CopyableId from "$lib/components/design-system/copyable-id.svelte";
    import OwnerCell from "$lib/components/design-system/owner-cell.svelte";
    import SelectionCell from "$lib/components/design-system/selection-cell.svelte";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import ActionMenu from "$lib/components/resource-group/action-menu.svelte";
    import type { MenuAction } from "$lib/components/resource-group/menu-action";
    import RgIcon from "$lib/components/rg-icon.svelte";
    import ServiceIcon from "$lib/components/shell/service-icon.svelte";
    import { formatUtc } from "$lib/utils/format";
    import type { OverviewRow } from "$lib/utils/global-resources";

    type Props = {
        row: OverviewRow;
        group?: ResourceGroup;
        owner?: string;
        selected: boolean;
        onSelect: () => void;
        onRestart?: () => void;
        onStop?: () => void;
    };

    let { row, group, owner, selected, onSelect, onRestart, onStop }: Props = $props();

    const href = $derived(row.href);
    const actions = $derived<MenuAction[]>([
        ...(href ? [{ label: "Open", icon: ExternalLink, onselect: () => goto(href) }] : []),
        ...(onRestart ? [{ label: "Restart", icon: RefreshCw, onselect: onRestart }] : []),
        ...(onStop ? [{ label: "Stop", icon: Square, onselect: onStop, disabled: row.status === "stopped" }] : []),
    ]);
</script>

<tr aria-selected={selected}>
    <SelectionCell checked={selected} label="Select {row.name}" ontoggle={onSelect} />
    <td>
        <div class="rs-name">
            <ServiceIcon plain name={row.service} brand={row.brand} />
            <span class="rs-text">
                {#if href}<a class="rs-link" {href}>{row.name}</a>{:else}<b>{row.name}</b>{/if}
                <span>{row.kind}</span>
            </span>
        </div>
    </td>
    <td>{#if row.status}<StatusIndicator status={row.status} />{:else}<span class="cx-soft">&mdash;</span>{/if}</td>
    <td><CopyableId id={row.id} short /></td>
    <td class="cx-soft">{row.detail}</td>
    <td>
        {#if group}
            <a class="cx-cell-link" href="/resource-groups/{group.id}">
                <RgIcon id={group.id} icon={group.icon} color={group.color} hasIconImage={group.has_icon_image} size={16} />{group.name}
            </a>
        {:else}
            <span class="cx-soft">&mdash;</span>
        {/if}
    </td>
    <OwnerCell name={owner} />
    <td class="cx-num">{formatUtc(row.createdAt)}</td>
    <td>{#if actions.length > 0}<ActionMenu label="Actions for {row.name}" {actions} />{/if}</td>
</tr>
