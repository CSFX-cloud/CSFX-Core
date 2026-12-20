<script lang="ts">
    import { Archive, Play, RefreshCw, Square, Trash2 } from "@lucide/svelte";
    import { page } from "$app/state";
    import { goto } from "$app/navigation";
    import { auth } from "$lib/auth/store.svelte";
    import { deleteWorkload, restartWorkload, stopWorkload } from "$lib/api/resource-groups";
    import { getNode } from "$lib/api/nodes";
    import ScopeBackup from "$lib/components/settings/scope-backup.svelte";
    import DeleteDialog from "$lib/components/resource-group/delete-dialog.svelte";
    import { resourceDeleteTarget, workloadDeletePreview } from "$lib/utils/delete-preview";
    import { useResourceGroupState } from "$lib/components/resource-group/rg-state.svelte";
    import { breadcrumb } from "$lib/components/shell/breadcrumb.svelte";
    import ServiceIcon from "$lib/components/shell/service-icon.svelte";
    import VmConsolePanel from "$lib/components/vm/vm-console-panel.svelte";
    import VmDetailsTab from "$lib/components/vm/vm-details-tab.svelte";
    import VmSettingsTab from "$lib/components/vm/vm-settings-tab.svelte";
    import WorkloadInsightsTab from "$lib/components/workload/workload-insights-tab.svelte";
    import WorkloadTimeline from "$lib/components/workload/workload-timeline.svelte";
    import WorkloadHero, { type MetaItem } from "$lib/components/workload/workload-hero.svelte";
    import PageTabs from "$lib/components/design-system/page-tabs.svelte";
    import { formatCapacity, formatUtc } from "$lib/utils/format";
    import { knownWorkloadIcon } from "$lib/utils/image-icon";
    import { MILLICORES_PER_VCPU } from "$lib/utils/vm-options";

    type Tab = "console" | "events" | "insights" | "details" | "settings";

    const TABS: { id: Tab; label: string }[] = [
        { id: "console", label: "Console" },
        { id: "events", label: "Events" },
        { id: "insights", label: "Performance" },
        { id: "details", label: "Details" },
        { id: "settings", label: "Settings" },
    ];

    const rg = useResourceGroupState();
    const workloadId: string = page.params.workloadId ?? "";

    let tab = $state<Tab>("console");
    let deleteDialog = $state<DeleteDialog | null>(null);
    let scopeBackup = $state<ScopeBackup | null>(null);
    let nodeIp = $state<string | null>(null);

    const workload = $derived(rg.workloads.find((candidate) => candidate.id === workloadId) ?? null);
    const name = $derived(workload?.service_name ?? workload?.name ?? "");
    const stopped = $derived(workload?.desired_state === "stopped" || workload?.status === "stopped");
    const usedIps = $derived(
        rg.workloads
            .filter((candidate) => candidate.id !== workloadId)
            .flatMap((candidate) => [candidate.guest_ip, ...(candidate.vm_config?.extra_nics ?? []).map((nic) => nic.ip)])
            .filter((ip): ip is string => ip !== null && ip !== undefined),
    );
    const meta = $derived<MetaItem[]>(
        workload
            ? [
                  { label: "Image", text: workload.image },
                  { label: "Compute", text: `${workload.cpu_millicores / MILLICORES_PER_VCPU} vCPU · ${formatCapacity(workload.memory_bytes)}` },
                  { label: "Group", text: rg.group?.name ?? "Resource group", href: `/resource-groups/${rg.rgId}` },
                  ...(nodeIp ? [{ label: "Node", text: nodeIp, newline: true }] : []),
                  { label: "Created", text: `${formatUtc(workload.created_at)} UTC`, newline: !nodeIp },
              ]
            : [],
    );

    function remove() {
        if (!workload) return;
        const { id } = workload;
        deleteDialog?.open(
            resourceDeleteTarget(rg.rgId, name, workloadDeletePreview(workload, rg), async () => {
                await deleteWorkload(id);
                await goto(`/resource-groups/${rg.rgId}`);
                await rg.load();
            }),
        );
    }

    const agentId = $derived(workload?.assigned_agent_id);

    $effect(() => {
        if (!agentId || !auth.user) return;
        getNode(agentId)
            .then((node) => (nodeIp = node.ip_address))
            .catch(() => (nodeIp = null));
    });

    $effect(() => {
        breadcrumb.set(rg.group && name ? `${rg.group.name} / ${name}` : null);
        return () => breadcrumb.set(null);
    });
</script>

<DeleteDialog bind:this={deleteDialog} />
<ScopeBackup bind:this={scopeBackup} />

<div class="db-content">
    {#if rg.loading}
        <div class="db-skeleton sv-skeleton" aria-hidden="true"></div>
    {:else if !workload}
        <p class="cx-hint cx-hint--error">VM not found.</p>
    {:else}
        <WorkloadHero kind="Virtual machine" title={name} id={workload.id} status={workload.status} reason={workload.status_reason} {meta}>
            {#snippet lead()}
                <ServiceIcon name="virtual-machines" plain brand={knownWorkloadIcon(workload.image, workload.runtime_class)} />
            {/snippet}
            {#snippet actions()}
                {#if stopped}
                    <button class="cx-icon-btn" type="button" disabled={rg.actionBusy} aria-label="Start" title="Start" onclick={() => rg.run(restartWorkload, workload.id, "Failed to start VM")}>
                        <Play class="cx-i" aria-hidden="true" />
                    </button>
                {:else}
                    <button class="cx-icon-btn" type="button" disabled={rg.actionBusy} aria-label="Stop" title="Stop" onclick={() => rg.run(stopWorkload, workload.id, "Failed to stop VM")}>
                        <Square class="cx-i" aria-hidden="true" />
                    </button>
                {/if}
                <button class="cx-icon-btn" type="button" disabled={rg.actionBusy} aria-label="Restart" title="Restart" onclick={() => rg.run(restartWorkload, workload.id, "Failed to restart VM")}>
                    <RefreshCw class="cx-i" aria-hidden="true" />
                </button>
                <button class="cx-icon-btn" type="button" aria-label="Back up" title="Back up" onclick={() => scopeBackup?.open("workload", workload.id, name)}>
                    <Archive class="cx-i" aria-hidden="true" />
                </button>
                <button class="cx-icon-btn nd-danger" type="button" disabled={rg.actionBusy} aria-label="Delete" title="Delete" onclick={remove}>
                    <Trash2 class="cx-i" aria-hidden="true" />
                </button>
            {/snippet}
            <PageTabs tabs={TABS} active={tab} label="VM sections" onselect={(id) => (tab = id)} />
        </WorkloadHero>

        {#if rg.actionError}<p class="cx-hint cx-hint--error">{rg.actionError}</p>{/if}

        {#if tab === "console"}
            {#key workload.id}
                <VmConsolePanel {workload} onchange={rg.load} />
            {/key}
        {:else if tab === "events"}
            <WorkloadTimeline {workload} />
        {:else if tab === "insights"}
            <WorkloadInsightsTab {workload} kind="VM" />
        {:else if tab === "settings"}
            <VmSettingsTab {workload} rgId={rg.rgId} volumes={rg.volumes} cidr={rg.group?.internal_cidr ?? ""} {usedIps} onSaved={rg.load} />
        {:else}
            <VmDetailsTab {workload} {nodeIp} groupName={rg.group?.name ?? "Resource group"} groupHref={`/resource-groups/${rg.rgId}`} />
        {/if}
    {/if}
</div>
