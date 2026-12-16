<script lang="ts">
    import { onDestroy, onMount } from "svelte";
    import { RefreshCw, Square, Trash2 } from "@lucide/svelte";
    import { page } from "$app/state";
    import { goto } from "$app/navigation";
    import { auth } from "$lib/auth/store.svelte";
    import { deleteStack, getStack, restartStack, stopStack, type Stack } from "$lib/api/resource-groups";
    import ComposeEditor from "$lib/components/resource-group/compose-editor.svelte";
    import StorageUsageTab from "$lib/components/resource-group/storage-usage-tab.svelte";
    import WorkloadTimeline from "$lib/components/workload/workload-timeline.svelte";
    import StackLogsTab from "$lib/components/resource-group/stack-logs-tab.svelte";
    import DeleteDialog from "$lib/components/resource-group/delete-dialog.svelte";
    import { resourceDeleteTarget, stackDeletePreview } from "$lib/utils/delete-preview";
    import { useResourceGroupState } from "$lib/components/resource-group/rg-state.svelte";
    import { breadcrumb } from "$lib/components/shell/breadcrumb.svelte";
    import ServiceIcon from "$lib/components/shell/service-icon.svelte";
    import WorkloadHero, { type MetaItem } from "$lib/components/workload/workload-hero.svelte";
    import PageTabs from "$lib/components/design-system/page-tabs.svelte";
    import { knownWorkloadIcon } from "$lib/utils/image-icon";
    import { storageRows } from "$lib/utils/storage";
    import { stackStatus } from "$lib/utils/resource-items";
    import { badgeClass, statusLabel } from "$lib/utils/tone";

    type Tab = "logs" | "events" | "services" | "storage" | "compose";

    const POLL_INTERVAL_MS = 5000;
    const TABS: { id: Tab; label: string }[] = [
        { id: "logs", label: "Logs" },
        { id: "events", label: "Events" },
        { id: "services", label: "Services" },
        { id: "storage", label: "Storage" },
        { id: "compose", label: "Compose" },
    ];

    const rg = useResourceGroupState();
    const stackId = page.params.stackId ?? "";
    const base = `/resource-groups/${rg.rgId}`;

    let stack = $state<Stack | null>(null);
    let tab = $state<Tab>("logs");
    let deleteDialog = $state<DeleteDialog | null>(null);

    const children = $derived(rg.workloads.filter((workload) => workload.stack_id === stackId));
    const storage = $derived(storageRows(children, rg.volumes));
    const stackReason = $derived.by(() => {
        const failing = children.find((child) => child.status_reason);
        return failing ? `${failing.service_name ?? failing.name}: ${failing.status_reason}` : null;
    });
    const running = $derived(children.filter((child) => child.status === "running").length);
    const name = $derived(stack?.name ?? "Stack");
    const meta = $derived<MetaItem[]>([
        { label: "Services", text: String(children.length) },
        { label: "Group", text: rg.group?.name ?? "Resource group", href: base },
    ]);

    function remove() {
        deleteDialog?.open(
            resourceDeleteTarget(rg.rgId, name, stackDeletePreview(children, rg), async () => {
                await deleteStack(stackId);
                await goto(base);
                await rg.load();
            }),
        );
    }

    async function done() {
        await rg.load();
        if (auth.user) stack = await getStack(stackId);
        tab = "logs";
    }

    onMount(async () => {
        if (auth.user) stack = await getStack(stackId);
    });

    $effect(() => {
        breadcrumb.set(rg.group ? `${rg.group.name} / ${name}` : null);
        return () => breadcrumb.set(null);
    });

    const pollInterval = setInterval(rg.load, POLL_INTERVAL_MS);

    onDestroy(() => clearInterval(pollInterval));
</script>

<DeleteDialog bind:this={deleteDialog} />

<div class="db-content">
    {#if rg.loading}
        <div class="db-skeleton sv-skeleton" aria-hidden="true"></div>
    {:else}
        <WorkloadHero
            kind="Compose stack"
            title={name}
            status={children.length ? stackStatus(children) : "pending"}
            statusText={children.length ? `${running}/${children.length} running` : undefined}
            reason={stackReason}
            {meta}
        >
            {#snippet lead()}
                <ServiceIcon name="docker-compose" plain />
            {/snippet}
            {#snippet actions()}
                <button class="cx-icon-btn" type="button" disabled={rg.actionBusy} aria-label="Stop" title="Stop" onclick={() => rg.run(stopStack, stackId, "Failed to stop stack")}>
                    <Square class="cx-i" aria-hidden="true" />
                </button>
                <button class="cx-icon-btn" type="button" disabled={rg.actionBusy} aria-label="Restart stack" title="Restart stack" onclick={() => rg.run(restartStack, stackId, "Failed to restart stack")}>
                    <RefreshCw class="cx-i" aria-hidden="true" />
                </button>
                <button class="cx-icon-btn nd-danger" type="button" disabled={rg.actionBusy || !stack} aria-label="Delete stack" title="Delete stack" onclick={remove}>
                    <Trash2 class="cx-i" aria-hidden="true" />
                </button>
            {/snippet}
            <PageTabs tabs={TABS} active={tab} label="Stack sections" onselect={(id) => (tab = id)} />
        </WorkloadHero>

        {#if rg.actionError}<p class="cx-hint cx-hint--error">{rg.actionError}</p>{/if}

        {#if tab === "logs"}
            {#key children.length}
                <StackLogsTab workloads={children} />
            {/key}
        {:else if tab === "events"}
            {#each children as child (child.id)}
                <WorkloadTimeline workload={child} />
            {/each}
        {:else if tab === "services"}
            <section class="cx-panel" aria-labelledby="stk-services">
                <div class="cx-panel__head">
                    <div><h2 class="cx-panel__title" id="stk-services">Services</h2><p class="cx-panel__sub">Containers that make up {name}</p></div>
                </div>
                <div class="db-scroll">
                    <table class="cx-table">
                        <thead><tr><th>Service</th><th>Status</th><th>Image</th></tr></thead>
                        <tbody>
                            {#each children as child (child.id)}
                                <tr class="nl-row">
                                    <td>
                                        <div class="rs-name">
                                            <ServiceIcon name="docker-containers" brand={knownWorkloadIcon(child.image, child.runtime_class)} />
                                            <a class="rs-link" href="{base}/container/{child.id}">{child.service_name ?? child.name}</a>
                                        </div>
                                    </td>
                                    <td><span class={badgeClass(child.status)}>{statusLabel(child.status)}</span></td>
                                    <td class="cx-num">{child.image}</td>
                                </tr>
                            {/each}
                        </tbody>
                    </table>
                </div>
            </section>
        {:else if tab === "storage"}
            <StorageUsageTab rows={storage} title={name} rgId={rg.rgId} available={[]} restart={() => restartStack(stackId)} onChanged={rg.load} />
        {:else}
            <ComposeEditor rgId={rg.rgId} groupName={rg.group?.name ?? "the group"} {stackId} onDone={done} />
        {/if}
    {/if}
</div>
