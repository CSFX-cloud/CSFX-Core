<script lang="ts">
    import type { Component } from "svelte";
    import { Trash2 } from "@lucide/svelte";
    import { goto } from "$app/navigation";
    import ActionMenu from "$lib/components/resource-group/action-menu.svelte";
    import type { MenuAction } from "$lib/components/resource-group/menu-action";
    import ServiceIcon from "$lib/components/shell/service-icon.svelte";
    import RowOwner from "$lib/components/resource-group/row-owner.svelte";
    import { formatUtc } from "$lib/utils/format";
    import type { Tone } from "$lib/utils/dashboard";
    import RowId from "$lib/components/resource-group/row-id.svelte";
    import RowSelect from "$lib/components/resource-group/row-select.svelte";
    import ResourceStatus from "$lib/components/resource-group/resource-status.svelte";

    type Props = {
        name: string;
        kind: string;
        service: string;
        openIcon: Component;
        href: string;
        tone: Tone;
        badgeLabel: string;
        id: string;
        owner?: string;
        selected?: boolean;
        onSelect?: () => void;
        detail: string;
        createdAt: string;
        onDelete: () => void;
    };

    let { name, kind, service, openIcon, href, tone, badgeLabel, id, owner, selected = false, onSelect, detail, createdAt, onDelete }: Props = $props();

    const actions = $derived<MenuAction[]>([
        { label: "Open", icon: openIcon, onselect: () => goto(href) },
        { label: "Delete", icon: Trash2, onselect: onDelete, danger: true },
    ]);
</script>

<tr aria-selected={selected}>
    <RowSelect checked={selected} label="Select {name}" ontoggle={onSelect} />
    <td>
        <div class="rs-name">
            <ServiceIcon plain name={service} />
            <span class="rs-text">
                <button class="rs-link" type="button" onclick={() => goto(href)}>{name}</button>
                <span>{kind}</span>
            </span>
        </div>
    </td>
    <td><ResourceStatus {tone} label={badgeLabel} /></td>
    <RowId {id} />
    <td class="cx-soft">{detail}</td>
    <td class="cx-soft">&mdash;</td>
    <RowOwner name={owner} />
    <td class="cx-num">{formatUtc(createdAt)}</td>
    <td><ActionMenu label="Actions for {name}" {actions} /></td>
</tr>
