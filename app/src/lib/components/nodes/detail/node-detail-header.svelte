<script lang="ts">
    import type { Component, Snippet } from "svelte";
    import { ArrowRight, Ban, MapPin, Pencil, Power, RefreshCw, Server, Trash2, Undo2, Wrench } from "@lucide/svelte";
    import { onMount } from "svelte";
    import { getMasterScheduling } from "$lib/api/cluster";
    import type { Node } from "$lib/api/nodes";
    import CopyableId from "$lib/components/design-system/copyable-id.svelte";
    import PageHeader from "$lib/components/design-system/page-header.svelte";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import type { NodeActions } from "$lib/components/nodes/detail/types";
    import { formatUptime } from "$lib/utils/format";
    import { statusLabel } from "$lib/utils/tone";

    type Props = {
        node: Node;
        uptimeSeconds: number | null;
        maintenanceRemaining: string | null;
        inMaintenance: boolean;
        busy: boolean;
        actions: NodeActions;
        children?: Snippet;
    };

    let { node, uptimeSeconds, maintenanceRemaining, inMaintenance, busy, actions: nodeActions, children }: Props = $props();

    let mastersEnabled = $state<boolean | null>(null);

    const items = $derived([
        { label: "Role", text: statusLabel(node.role) },
        ...(node.role !== "master" || mastersEnabled == null ? [] : [{ label: "Workloads", text: mastersEnabled ? "Accepted" : "Protected" }]),
        { label: "Zone", text: node.zone },
        { label: "IP", text: node.ip_address ?? "No address" },
        { label: "Agent", text: `v${node.agent_version}` },
        { label: "OS", text: `${node.os_type} ${node.os_version} · ${node.architecture}` },
        ...(uptimeSeconds == null ? [] : [{ label: "Uptime", text: formatUptime(uptimeSeconds) }]),
    ]);

    onMount(async () => {
        try {
            mastersEnabled = await getMasterScheduling();
        } catch {
            mastersEnabled = null;
        }
    });
</script>

{#snippet iconButton(label: string, Icon: Component, onclick: () => void, tone = "")}
    <button class="cx-icon-btn {tone}" type="button" disabled={busy} aria-label={label} title={label} {onclick}>
        <Icon class="cx-i" aria-hidden="true" />
    </button>
{/snippet}

<PageHeader kind="Node" title={node.name} {children}>
    {#snippet icon()}<Server class="cx-i" />{/snippet}
    {#snippet status()}
        <StatusIndicator status={node.status} />
        {#if node.cordoned}<StatusIndicator tone="warning" label="Cordoned" />{/if}
        {#if inMaintenance}<StatusIndicator tone="warning" label="Maintenance{maintenanceRemaining ? ` · ${maintenanceRemaining}` : ''}" />{/if}
    {/snippet}
    {#snippet actions()}
        {@render iconButton("Rename node", Pencil, nodeActions.rename)}
        {@render iconButton("Set zone", MapPin, nodeActions.setZone)}
        {#if inMaintenance}
            {@render iconButton("End maintenance", Wrench, nodeActions.endMaintenance, "nd-warn")}
        {:else}
            {@render iconButton("Start maintenance", Wrench, nodeActions.startMaintenance)}
        {/if}
        {#if node.cordoned}
            {@render iconButton("Uncordon node", Undo2, nodeActions.uncordon)}
            {@render iconButton("Remove from cluster", Trash2, nodeActions.remove, "nd-danger")}
        {:else}
            {@render iconButton("Cordon node", Ban, nodeActions.cordon)}
            {@render iconButton("Drain workloads", ArrowRight, nodeActions.drain)}
        {/if}
        {@render iconButton("Restart", RefreshCw, nodeActions.reboot)}
        {@render iconButton("Power off", Power, nodeActions.powerOff, "nd-danger")}
    {/snippet}
    {#snippet meta()}
        <CopyableId id={node.id} />
        {#each items as item (item.label)}
            <span>{item.label} <b>{item.text}</b></span>
        {/each}
    {/snippet}
</PageHeader>
