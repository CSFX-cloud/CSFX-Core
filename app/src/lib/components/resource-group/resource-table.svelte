<script lang="ts">
    import { Box, Cpu, ExternalLink, HardDrive, KeyRound, Plus, RefreshCw, Search, ShieldCheck, Square, X } from "@lucide/svelte";
    import type { Component } from "svelte";
    import type { Gateway } from "$lib/api/ingress";
    import {
        deleteBucket,
        deleteStack,
        deleteVolume,
        deleteWorkload,
        restartStack,
        restartWorkload,
        stopStack,
        stopWorkload,
        type Bucket,
        type Volume,
        type Workload,
    } from "$lib/api/resource-groups";
    import { deleteRegistry, type Registry } from "$lib/api/registries";
    import { deleteSite, redeploySite, type SiteSummary } from "$lib/api/sites";
    import { deleteVault, type Vault } from "$lib/api/vaults";
    import { ROLLOUT_STEPS, rolloutStep } from "$lib/utils/rollout";
    import { buildResourceItems, filterResources, itemStatus, searchResources, workloadHref, type ResourceItem, type ResourceTab } from "$lib/utils/resource-items";
    import {
        singleDeletePreview,
        stackDeletePreview,
        stopAndWait,
        volumeDeletePreview,
        workloadDeletePreview,
        displayName,
        type DeleteEntry,
        type DeletePreview,
        type GroupInventory,
    } from "$lib/utils/delete-preview";
    import BucketRow from "./bucket-row.svelte";
    import FilterSelect from "./filter-select.svelte";
    import RolloutPanel from "./rollout-panel.svelte";
    import RowSelect from "./row-select.svelte";
    import DeleteDialog from "./delete-dialog.svelte";
    import SiteRow from "./site-row.svelte";
    import StackRow from "./stack-row.svelte";
    import SimpleResourceRow from "./simple-resource-row.svelte";
    import VolumeRow from "./volume-row.svelte";
    import WorkloadRow from "./workload-row.svelte";

    const TABS: { value: ResourceTab; label: string; icon?: Component }[] = [
        { value: "all", label: "All" },
        { value: "compute", label: "Compute", icon: Cpu },
        { value: "containers", label: "Containers", icon: Box },
        { value: "storage", label: "Storage", icon: HardDrive },
        { value: "security", label: "Security", icon: ShieldCheck },
    ];
    const KIND_OPTIONS = [
        { value: "vm", label: "Virtual machine", service: "virtual-machines" },
        { value: "container", label: "Container", service: "docker-containers" },
        { value: "stack", label: "Stack", service: "docker-compose" },
        { value: "volume", label: "Volume", service: "block-storage" },
        { value: "bucket", label: "Bucket", service: "object-storage" },
        { value: "vault", label: "Key vault", service: "key-vault" },
        { value: "site", label: "Web app", service: "web-apps" },
        { value: "registry", label: "Registry", service: "container-registry" },
    ];
    const NODE_ID_LENGTH = 8;

    type Props = {
        groupId: string;
        groupName: string;
        base: string;
        workloads: Workload[];
        volumes: Volume[];
        buckets: Bucket[];
        vaults: Vault[];
        sites: SiteSummary[];
        registries: Registry[];
        gateways: Gateway[];
        nodeNames: Map<string, string>;
        owners: Map<string, string>;
        onChanged: () => Promise<void>;
        onError: (message: string) => void;
    };

    let { groupId, groupName, base, workloads, volumes, buckets, vaults, sites, registries, gateways, nodeNames, owners, onChanged, onError }: Props = $props();

    let view = $state("");
    let kindFilter = $state("");
    let statusFilter = $state("");
    let expandedRollouts = $state<Set<string>>(new Set());
    let query = $state("");
    let dense = $state(false);
    let selection = $state<Set<string>>(new Set());
    let expandedStacks = $state<Set<string>>(new Set());
    let deleteDialog = $state<DeleteDialog | null>(null);

    const allResources = $derived(buildResourceItems(workloads, volumes, buckets, vaults, sites, registries));
    const viewTab = $derived<ResourceTab>(view === "" ? "all" : (view as ResourceTab));
    const statusOptions = $derived([...new Set(allResources.map(itemStatus))].sort().map((value) => ({ value, label: value.replaceAll("_", " "), status: value })));
    const visible = $derived(
        searchResources(filterResources(allResources, viewTab), query).filter(
            (item) => (kindFilter === "" || item.kind === kindFilter) && (statusFilter === "" || itemStatus(item) === statusFilter),
        ),
    );

    const itemKey = (item: ResourceItem) => `${item.kind}:${item.kind === "stack" ? item.data.stack_id : item.data.id}`;
    const selectedItems = $derived(visible.filter((item) => selection.has(itemKey(item))));
    const bulkTargets = $derived(selectedItems.filter((item) => item.kind === "container" || item.kind === "vm" || item.kind === "stack"));
    const allState = $derived<boolean | "mixed">(selectedItems.length === 0 ? false : selectedItems.length === visible.length ? true : "mixed");

    function toggleItem(item: ResourceItem) {
        const next = new Set(selection);
        const key = itemKey(item);
        if (!next.delete(key)) next.add(key);
        selection = next;
    }

    function toggleAll() {
        selection = allState === true ? new Set() : new Set(visible.map(itemKey));
    }

    function bulk(action: "restart" | "stop") {
        const calls = bulkTargets.map((item) => {
            if (item.kind === "stack") return (action === "stop" ? stopStack : restartStack)(item.data.stack_id);
            if (item.kind === "container" || item.kind === "vm") return (action === "stop" ? stopWorkload : restartWorkload)(item.data.id);
            return Promise.resolve();
        });
        return run(async () => {
            await Promise.all(calls);
            selection = new Set();
        }, `Failed to ${action} resources`);
    }

    async function run(action: () => Promise<unknown>, failure: string) {
        try {
            await action();
            await onChanged();
        } catch (e) {
            onError(e instanceof Error ? e.message : failure);
        }
    }

    function inventory(): GroupInventory {
        return { workloads, volumes, buckets, vaults, sites, registries, gateways };
    }

    function requestDelete(title: string, name: string, preview: DeletePreview, remove: () => Promise<unknown>) {
        deleteDialog?.open({
            title,
            name,
            requireStop: false,
            load: async () => preview,
            run: async (loaded, stopRunning) => {
                if (stopRunning) await stopAndWait(groupId, loaded.running);
                await remove();
                await onChanged();
            },
        });
    }

    function requestSimpleDelete(title: string, entry: DeleteEntry, remove: () => Promise<unknown>) {
        requestDelete(title, entry.name, singleDeletePreview(entry), remove);
    }

    function toggleStack(stackId: string) {
        const next = new Set(expandedStacks);
        if (!next.delete(stackId)) next.add(stackId);
        expandedStacks = next;
    }

    function updateRole(workload: Workload): "new" | "old" | null {
        if (workload.replaces_workload_id) return "new";
        if (workload.retire_after) return "old";
        return workloads.some((other) => other.replaces_workload_id === workload.id) ? "old" : null;
    }

    function rolloutOf(workload: Workload) {
        const previous = workloads.find((other) => other.id === workload.replaces_workload_id);
        if (!previous) return undefined;
        const open = expandedRollouts.has(workload.id);
        const ontoggle = () => {
            const next = new Set(expandedRollouts);
            if (!next.delete(workload.id)) next.add(workload.id);
            expandedRollouts = next;
        };
        const done = rolloutStep(workload, previous);
        return { previous, open, progress: `${done}/${ROLLOUT_STEPS.length}`, fraction: done / ROLLOUT_STEPS.length, ontoggle };
    }

    function updateLabel(workload: Workload): string | undefined {
        const replaced = workloads.find((other) => other.id === workload.replaces_workload_id);
        return replaced ? (replaced.service_name ?? replaced.name) : undefined;
    }

    function workloadIcon(workload: Workload): string {
        if (gateways.some((gateway) => gateway.workload_id === workload.id)) return "api-gateway";
        return workload.runtime_class === "vm" ? "virtual-machines" : "docker-containers";
    }

    function nodeName(agentId: string | null): string {
        if (!agentId) return "—";
        return nodeNames.get(agentId) ?? agentId.slice(0, NODE_ID_LENGTH);
    }
</script>

{#snippet workloadRow(w: Workload, indented: boolean)}
    <WorkloadRow
        {w}
        {indented}
        owner={owners.get(w.id)}
        selected={selection.has(`${w.runtime_class === "vm" ? "vm" : "container"}:${w.id}`)}
        onSelect={indented ? undefined : () => toggleItem({ kind: w.runtime_class === "vm" ? "vm" : "container", data: w })}
        update={updateRole(w)}
        rollout={rolloutOf(w)}
        label={updateLabel(w)}
        href={workloadHref(base, w, gateways)}
        icon={workloadIcon(w)}
        nodeName={nodeName(w.assigned_agent_id)}
        onRestart={() => run(() => restartWorkload(w.id), "Failed to restart container")}
        onStop={() => run(() => stopWorkload(w.id), "Failed to stop container")}
        onDelete={() => requestDelete(`Delete ${displayName(w)}`, displayName(w), workloadDeletePreview(w, inventory()), () => deleteWorkload(w.id))}
    />
    {@const rollout = rolloutOf(w)}
    {#if rollout?.open && !w.rollout_error}
        <tr class="rg-roll-row"><td colspan="9"><RolloutPanel next={w} previous={rollout.previous} owner={owners.get(w.id)} /></td></tr>
    {/if}
{/snippet}

<DeleteDialog bind:this={deleteDialog} />

{#if allResources.length === 0}
    <section class="cx-stage empty" aria-label="No resources">
        <div class="cx-stage__canvas"></div>
        <div class="empty__in">
            <span class="glow" aria-hidden="true"><Plus class="cx-i" /></span>
            <h2>Nothing runs in {groupName} yet.</h2>
            <p>Add a VM, container, volume or bucket. It joins this group's private network automatically.</p>
            <a class="cx-btn cx-btn--primary cx-btn--sm" href="{base}/add" style="margin-top: 8px">
                <Plus class="cx-i" aria-hidden="true" />
                Add resource
            </a>
        </div>
    </section>
{:else}
    <section class="rg-list" aria-label="Resources in {groupName}">
        <div class="rg-bar2">
            <label class="rg-filter">
                <Search class="cx-i" aria-hidden="true" />
                <input type="search" placeholder="Filter by name" aria-label="Filter by name" bind:value={query} />
            </label>
            <FilterSelect label="View" bind:value={view} allLabel="All resources" options={TABS.slice(1)} />
            <FilterSelect label="Type" bind:value={kindFilter} options={KIND_OPTIONS} />
            <FilterSelect label="Status" bind:value={statusFilter} options={statusOptions} />
            <div class="rg-seg" role="group" aria-label="Row density">
                <button type="button" aria-pressed={!dense} onclick={() => (dense = false)}>Comfortable</button>
                <button type="button" aria-pressed={dense} onclick={() => (dense = true)}>Compact</button>
            </div>
            <button class="cx-icon-btn rg-refresh" type="button" aria-label="Refresh" onclick={() => run(async () => {}, "Failed to refresh")}>
                <RefreshCw class="cx-i" aria-hidden="true" />
            </button>
        </div>
        {#if selectedItems.length > 0}
            <div class="rg-bulk" role="toolbar" aria-label="Bulk actions">
                <b>{selectedItems.length} selected</b>
                <button class="cx-btn cx-btn--secondary cx-btn--sm" type="button" disabled={bulkTargets.length === 0} onclick={() => bulk("restart")}>
                    <RefreshCw class="cx-i" aria-hidden="true" />Restart
                </button>
                <button class="cx-btn cx-btn--secondary cx-btn--sm" type="button" disabled={bulkTargets.length === 0} onclick={() => bulk("stop")}>
                    <Square class="cx-i" aria-hidden="true" />Stop
                </button>
                <button class="cx-icon-btn cx-icon-btn--sm rg-bulk__x" type="button" aria-label="Clear selection" onclick={() => (selection = new Set())}>
                    <X class="cx-i" aria-hidden="true" />
                </button>
            </div>
        {/if}
        <div class="rg-tbl">
            <table class="cx-table rg-table" class:rg-table--dense={dense}>
                <thead><tr><RowSelect header checked={allState} label="Select all" ontoggle={toggleAll} /><th>Name</th><th>Status</th><th>ID</th><th>Details</th><th>Location</th><th>Owner</th><th>Created (UTC)</th><th><span class="db-sr-only">Actions</span></th></tr></thead>
                <tbody>
                    {#each visible as item (item.kind + (item.kind === "stack" ? item.data.stack_id : item.data.id))}
                        {#if item.kind === "container" || item.kind === "vm"}
                            {@render workloadRow(item.data, false)}
                        {:else if item.kind === "stack"}
                            {@const stack = item.data}
                            {@const expanded = expandedStacks.has(stack.stack_id)}
                            <StackRow
                                {stack}
                                {expanded}
                                owner={owners.get(stack.stack_id)}
                                selected={selection.has(itemKey(item))}
                                onSelect={() => toggleItem(item)}
                                href="{base}/stack/{stack.stack_id}"
                                nodeName={nodeName(stack.children[0]?.assigned_agent_id ?? null)}
                                onToggle={() => toggleStack(stack.stack_id)}
                                onRestart={() => run(() => restartStack(stack.stack_id), "Failed to restart stack")}
                                onStop={() => run(() => stopStack(stack.stack_id), "Failed to stop stack")}
                                onDelete={() => requestDelete(`Delete ${stack.stack_name}`, stack.stack_name, stackDeletePreview(stack.children, inventory()), () => deleteStack(stack.stack_id))}
                            />
                            {#if expanded}
                                {#each stack.children as child (child.id)}
                                    {@render workloadRow(child, true)}
                                {/each}
                            {/if}
                        {:else if item.kind === "volume"}
                            <VolumeRow v={item.data} owner={owners.get(item.data.id)} selected={selection.has(itemKey(item))} onSelect={() => toggleItem(item)} onDelete={() => requestDelete(`Delete ${item.data.name}`, item.data.name, volumeDeletePreview(item.data, inventory()), () => deleteVolume(item.data.id))} />
                        {:else if item.kind === "vault"}
                            <SimpleResourceRow
                                name={item.data.name}
                                kind="Key Vault"
                                service="key-vault"
                                openIcon={KeyRound}
                                href="{base}/vault/{item.data.id}"
                                tone={item.data.sealed ? "warning" : "success"}
                                badgeLabel={item.data.sealed ? "Sealed" : "Unsealed"}
                                id={item.data.id}
                                owner={owners.get(item.data.id)}
                                selected={selection.has(itemKey(item))}
                                onSelect={() => toggleItem(item)}
                                detail="Soft delete {item.data.soft_delete_days} days"
                                createdAt={item.data.created_at}
                                onDelete={() => requestSimpleDelete(`Delete ${item.data.name}`, { type: "Vault", name: item.data.name, status: item.data.sealed ? "sealed" : "active" }, () => deleteVault(item.data.resource_group_id, item.data.id))}
                            />
                        {:else if item.kind === "registry"}
                            <SimpleResourceRow
                                name={item.data.name}
                                kind="Container Registry"
                                service="container-registry"
                                openIcon={ExternalLink}
                                href="{base}/registry/{item.data.id}"
                                tone="success"
                                badgeLabel="Active"
                                id={item.data.id}
                                owner={owners.get(item.data.id)}
                                selected={selection.has(itemKey(item))}
                                onSelect={() => toggleItem(item)}
                                detail={item.data.prefix}
                                createdAt={item.data.created_at}
                                onDelete={() => requestSimpleDelete(`Delete ${item.data.name}`, { type: "Registry", name: item.data.name, status: "active" }, () => deleteRegistry(item.data.resource_group_id, item.data.id))}
                            />
                        {:else if item.kind === "site"}
                            <SiteRow
                                s={item.data}
                                owner={owners.get(item.data.id)}
                                selected={selection.has(itemKey(item))}
                                onSelect={() => toggleItem(item)}
                                href="{base}/site/{item.data.id}"
                                onRedeploy={() => run(() => redeploySite(item.data.resource_group_id, item.data.id), "Failed to start deployment")}
                                onDelete={() => requestSimpleDelete(`Delete ${item.data.name}`, { type: "Web app", name: item.data.name, status: item.data.latest?.status ?? "no deployment" }, () => deleteSite(item.data.resource_group_id, item.data.id))}
                            />
                        {:else}
                            <BucketRow
                                b={item.data}
                                owner={owners.get(item.data.id)}
                                selected={selection.has(itemKey(item))}
                                onSelect={() => toggleItem(item)}
                                onDelete={() => requestSimpleDelete(`Delete ${item.data.name}`, { type: "Bucket", name: item.data.name, status: item.data.status }, () => deleteBucket(item.data.id))}
                            />
                        {/if}
                    {/each}
                </tbody>
            </table>
        </div>
    </section>
{/if}
