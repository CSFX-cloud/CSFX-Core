<script lang="ts">
    import { ExternalLink, Rocket, Trash2 } from "@lucide/svelte";
    import { goto } from "$app/navigation";
    import type { SiteSummary } from "$lib/api/sites";
    import ActionMenu from "$lib/components/resource-group/action-menu.svelte";
    import type { MenuAction } from "$lib/components/resource-group/menu-action";
    import ServiceIcon from "$lib/components/shell/service-icon.svelte";
    import OwnerCell from "$lib/components/design-system/owner-cell.svelte";
    import { formatUtc } from "$lib/utils/format";
    import CopyableId from "$lib/components/design-system/copyable-id.svelte";
    import SelectionCell from "$lib/components/design-system/selection-cell.svelte";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import { deploymentStatus, repoLabel } from "$lib/utils/site-status";

    let { s, href, owner, selected = false, onSelect, onRedeploy, onDelete }: { s: SiteSummary; href: string; owner?: string; selected?: boolean; onSelect?: () => void; onRedeploy: () => void; onDelete: () => void } = $props();

    const status = $derived(deploymentStatus(s.latest?.status));
    const domain = $derived(s.domains[0]);
    const actions = $derived<MenuAction[]>([
        { label: "Open", icon: ExternalLink, onselect: () => goto(href) },
        { label: "Redeploy", icon: Rocket, onselect: onRedeploy },
        { label: "Delete", icon: Trash2, onselect: onDelete, danger: true },
    ]);
</script>

<tr aria-selected={selected}>
    <SelectionCell checked={selected} label="Select {s.name}" ontoggle={onSelect} />
    <td>
        <div class="rs-name">
            <ServiceIcon plain name="web-apps" />
            <span class="rs-text">
                <button class="rs-link" type="button" onclick={() => goto(href)}>{s.name}</button>
                <span>{s.mode === "static" ? "Static site" : "Container app"}</span>
            </span>
        </div>
    </td>
    <td><StatusIndicator tone={status.tone} label={status.label} /></td>
    <td><CopyableId id={s.id} short /></td>
    <td class="cx-soft">{domain ?? repoLabel(s.repo_url)}</td>
    <td class="cx-soft">&mdash;</td>
    <OwnerCell name={owner} />
    <td class="cx-num">{formatUtc(s.created_at)}</td>
    <td><ActionMenu label="Actions for {s.name}" {actions} /></td>
</tr>
