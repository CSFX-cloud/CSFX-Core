<script lang="ts">
    import { onDestroy } from "svelte";
    import { Play, RefreshCw, Square, Trash2 } from "@lucide/svelte";
    import { page } from "$app/state";
    import { goto } from "$app/navigation";
    import { auth } from "$lib/auth/store.svelte";
    import { deleteWorkload, restartWorkload, stopWorkload } from "$lib/api/resource-groups";
    import { getNode } from "$lib/api/nodes";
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

    const POLL_INTERVAL_MS = 5000;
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
    let actionError = $state<string | null>(null);
    let actionBusy = $state(false);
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

    async function runAction(action: (id: string) => Promise<unknown>, failure: string) {
        if (!workload) return false;
        actionBusy = true;
        actionError = null;
        try {
            await action(workload.id);
            await rg.load();
            return true;
        } catch (e) {
            actionError = e instanceof Error ? e.message : failure;
            return false;
        } finally {
            actionBusy = false;
        }
    }

    async function remove() {
        if (!confirm(`Delete ${name}?`)) return;
        if (await runAction(deleteWorkload, "Failed to delete VM")) goto(`/resource-groups/${rg.rgId}`);
    }

    $effect(() => {
        const agentId = workload?.assigned_agent_id;
        if (!agentId || !auth.user) return;
        getNode(agentId)
            .then((node) => (nodeIp = node.ip_address))
            .catch(() => (nodeIp = null));
    });

    $effect(() => {
        breadcrumb.set(rg.group && name ? `${rg.group.name} / ${name}` : null);
        return () => breadcrumb.set(null);
    });

    const pollInterval = setInterval(rg.load, POLL_INTERVAL_MS);

    onDestroy(() => clearInterval(pollInterval));
</script>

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
                    <button class="cx-icon-btn" type="button" disabled={actionBusy} aria-label="Start" title="Start" onclick={() => runAction(restartWorkload, "Failed to start VM")}>
                        <Play class="cx-i" aria-hidden="true" />
                    </button>
                {:else}
                    <button class="cx-icon-btn" type="button" disabled={actionBusy} aria-label="Stop" title="Stop" onclick={() => runAction(stopWorkload, "Failed to stop VM")}>
                        <Square class="cx-i" aria-hidden="true" />
                    </button>
                {/if}
                <button class="cx-icon-btn" type="button" disabled={actionBusy} aria-label="Restart" title="Restart" onclick={() => runAction(restartWorkload, "Failed to restart VM")}>
                    <RefreshCw class="cx-i" aria-hidden="true" />
                </button>
                <button class="cx-icon-btn nd-danger" type="button" disabled={actionBusy} aria-label="Delete" title="Delete" onclick={remove}>
                    <Trash2 class="cx-i" aria-hidden="true" />
                </button>
            {/snippet}
            <PageTabs tabs={TABS} active={tab} label="VM sections" onselect={(id) => (tab = id)} />
        </WorkloadHero>

        {#if actionError}<p class="cx-hint cx-hint--error">{actionError}</p>{/if}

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
