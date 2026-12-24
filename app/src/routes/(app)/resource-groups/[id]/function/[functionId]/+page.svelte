<script lang="ts">
    import { untrack } from "svelte";
    import { Trash2 } from "@lucide/svelte";
    import { goto } from "$app/navigation";
    import { page } from "$app/state";
    import { auth } from "$lib/auth/store.svelte";
    import { deleteFunction, getFunction, updateFunction, type FunctionSettings, type ServerlessFunction } from "$lib/api/functions";
    import CopyableId from "$lib/components/design-system/copyable-id.svelte";
    import PageHeader from "$lib/components/design-system/page-header.svelte";
    import PageTabs from "$lib/components/design-system/page-tabs.svelte";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import FunctionCodeTab from "$lib/components/function/function-code-tab.svelte";
    import FunctionInvocationsTab from "$lib/components/function/function-invocations-tab.svelte";
    import FunctionOverviewTab from "$lib/components/function/function-overview-tab.svelte";
    import FunctionQueuePanel from "$lib/components/function/function-queue-panel.svelte";
    import FunctionRoutesPanel from "$lib/components/function/function-routes-panel.svelte";
    import FunctionSchedulesPanel from "$lib/components/function/function-schedules-panel.svelte";
    import FunctionSettingsForm from "$lib/components/function/function-settings-form.svelte";
    import FunctionTestTab from "$lib/components/function/function-test-tab.svelte";
    import FunctionVersionsTab from "$lib/components/function/function-versions-tab.svelte";
    import { useResourceGroupState } from "$lib/components/resource-group/rg-state.svelte";
    import { breadcrumb } from "$lib/components/shell/breadcrumb.svelte";
    import ServiceIcon from "$lib/components/shell/service-icon.svelte";
    import { deploymentState, runtimeLabel } from "$lib/utils/functions";

    type Tab = "overview" | "code" | "test" | "logs" | "versions" | "triggers" | "settings";

    const TABS: { id: Tab; label: string }[] = [
        { id: "overview", label: "Overview" },
        { id: "code", label: "Code" },
        { id: "test", label: "Test" },
        { id: "logs", label: "Logs" },
        { id: "versions", label: "Versions" },
        { id: "triggers", label: "Triggers" },
        { id: "settings", label: "Settings" },
    ];

    const rg = useResourceGroupState();
    const functionId = page.params.functionId ?? "";
    const base = `/resource-groups/${rg.rgId}`;
    const requestedTab = page.url.searchParams.get("tab");

    let fn = $state<ServerlessFunction | null>(null);
    let tab = $state<Tab>(TABS.find((candidate) => candidate.id === requestedTab)?.id ?? "overview");
    let loading = $state(true);
    let codeOpened = $state(requestedTab === "code");
    const tabs = $derived(fn?.runtime === "image" ? TABS.filter(({ id }) => id !== "code") : TABS);
    let busy = $state(false);
    let error = $state<string | null>(null);

    async function load() {
        try {
            fn = await getFunction(rg.rgId, functionId);
            error = null;
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to load the function";
        } finally {
            loading = false;
        }
    }

    function open(id: Tab) {
        tab = id;
        codeOpened ||= id === "code";
    }

    async function changed() {
        await Promise.all([load(), rg.load()]);
    }

    async function save(settings: FunctionSettings) {
        fn = await updateFunction(rg.rgId, functionId, settings);
    }

    async function remove() {
        if (!fn || !confirm(`Delete ${fn.name} with all versions, schedules and logs? This cannot be undone.`)) return;
        busy = true;
        try {
            await deleteFunction(rg.rgId, functionId);
            await rg.load();
            await goto(base);
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to delete the function";
            busy = false;
        }
    }

    $effect(() => {
        if (auth.user) untrack(load);
    });

    $effect(() => {
        breadcrumb.set(fn?.name ?? functionId.slice(0, 8));
        return () => breadcrumb.set(null);
    });
</script>

<div class="db-content">
    {#if loading}
        <div class="db-skeleton sv-skeleton" aria-hidden="true"></div>
    {:else if !fn}
        <p class="cx-hint cx-hint--error">{error ?? "Function not found"}</p>
    {:else}
        <PageHeader kind="Function" title={fn.name}>
            {#snippet icon()}<ServiceIcon name="functions" plain />{/snippet}
            {#snippet status()}{#if fn}<StatusIndicator {...deploymentState(fn.current_version_id)} />{/if}{/snippet}
            {#snippet meta()}
                <CopyableId id={functionId} />
                {#if fn}<span>{runtimeLabel(fn.runtime)}, {fn.memory_mib} MiB</span>{/if}
                <span>Group <b><a href={base}>{rg.group?.name ?? "Resource group"}</a></b></span>
            {/snippet}
            {#snippet actions()}
                <button class="cx-icon-btn nd-danger" type="button" disabled={busy} aria-label="Delete function" title="Delete function" onclick={remove}>
                    <Trash2 class="cx-i" aria-hidden="true" />
                </button>
            {/snippet}
            <PageTabs {tabs} active={tab} label="Function sections" onselect={open} />
        </PageHeader>

        {#if error}<p class="cx-hint cx-hint--error" role="alert">{error}</p>{/if}

        {#if codeOpened && fn.runtime !== "image"}
            <div hidden={tab !== "code"}><FunctionCodeTab rgId={rg.rgId} {fn} onChanged={changed} /></div>
        {/if}
        {#if tab === "overview"}
            <FunctionOverviewTab rgId={rg.rgId} {functionId} />
        {:else if tab === "test"}
            <FunctionTestTab rgId={rg.rgId} {functionId} deployed={fn.current_version_id !== null} />
        {:else if tab === "logs"}
            <FunctionInvocationsTab rgId={rg.rgId} {functionId} />
        {:else if tab === "versions"}
            <FunctionVersionsTab rgId={rg.rgId} {fn} onChanged={changed} />
        {:else if tab === "triggers"}
            <div class="cx-sections">
                <FunctionRoutesPanel rgId={rg.rgId} {functionId} gateways={rg.gateways} />
                <FunctionSchedulesPanel rgId={rg.rgId} {functionId} />
                <FunctionQueuePanel rgId={rg.rgId} {functionId} />
            </div>
        {:else if tab === "settings"}
            <section class="cx-section" aria-labelledby="fn-settings">
                <div class="cx-section__head"><div><h2 id="fn-settings">Settings</h2><p>New settings apply to new instances, running calls finish first.</p></div></div>
                {#key fn.updated_at}
                    <FunctionSettingsForm runtime={fn.runtime} initial={fn} submitLabel="Save" busyLabel="Saving" failure="Failed to save the settings" {save} />
                {/key}
            </section>
        {/if}
    {/if}
</div>
